# Disk Scanner Engine — Tasarım Belgesi

## 1. Proje Niyeti

CleanMyMac'in Space Lens özelliğine benzer, macOS/Windows/Linux üzerinde çalışan bir disk alan analiz ve temizleme uygulaması geliştiriyoruz. Proje iki katmandan oluşacak:

- **Engine (Rust):** Dosya sistemi tarama, boyut hesaplama, silme işlemleri — headless, hiçbir UI bağımlılığı olmayan saf bir kütüphane
- **GUI (sonra planlanacak):** Engine'in üzerine oturacak görsel arayüz

Bu belge sadece engine katmanını kapsar. GUI kararları henüz verilmedi.

---

## 2. Neden Sıfırdan Yazıyoruz (Fork Değil)

Mevcut en güçlü engine **dua-cli** (Byron/dua-cli, 5.6K star, 1,063+ commit, MIT lisans). Ama headless ayırmak pratik değil çünkü:

- Engine kodu TUI'ya (ratatui) sıkı bağlı, temiz bir lib/api ayrımı yok
- `petgraph` ile tree tutuyor — u32 node limiti var (~4.3B max), 1M entry = 60MB RAM, bizim GUI kullanımı için verimsiz. Ayrıca Issue #224'te kanıtlandığı gibi: milyonlarca dosyalı remote share taramalarında petgraph tree building single-core CPU bottleneck oluşturuyor (500 entry/s'de tıkanıyor)
- Progress mekanizması basit bir `AtomicBool` throttle, GUI'ye streaming için yetersiz
- Incremental tree update yok, tüm ağacı tek seferde build ediyor
- Engine kodu aslında ~300 satır — jwalk konfigürasyonu + tree building + size aggregation

**Kararımız:** dua-cli'nin engine flow'unu ve 5 yıllık deneyiminden çıkan dersleri referans alarak, kendi headless `disk-scanner` crate'imizi sıfırdan yazıyoruz.

---

## 3. Engine Bileşenleri

| Bileşen | Crate | Neden Bu |
|---------|-------|----------|
| Paralel dizin tarama | `jwalk` (0.8.1) | walkdir'den 4x hızlı, rayon tabanlı directory-level paralellik, SSD'yi doyuracak hızda. dua-cli ve spaceman tarafından kanıtlanmış. |
| Tree yapısı | `slotmap` veya arena allocator | petgraph'ın u32 limiti ve bellek verimsizliği yok. Flat arena ile parent-child ilişkisi, cache-friendly. Milyon+ entry'de petgraph'ın CPU bottleneck'i de ortadan kalkar. |
| Boyut hesaplama | Custom | Hiyerarşik aggregation, apparent size vs actual disk usage ayrımı. Dizin inode boyutları dahil. dua-cli referans. |
| Dosya silme | `trash` (5.2+) | OS-native çöp kutusuna gönderme. macOS Trash, Windows Recycle Bin, Linux freedesktop trash. **Not:** chrono bağımlılığı yok olan versiyon kullan (UB riski), FreeBSD desteği yok — feature gate arkasına al. |
| Disk bilgisi | `sysinfo` | Toplam/kullanılan disk alanı, mount point'ler, filesystem tipi. |
| Dosya izleme | `notify` | Gerçek zamanlı dosya sistemi değişiklikleri (opsiyonel, sonra eklenebilir). |
| Paralellik | `rayon` | jwalk zaten kullanıyor, ek paralel iş için (boyut aggregation vb). |
| Serializasyon | `serde` + `serde_json` | GUI katmanına veri aktarımı, cache'leme, export. |
| Cross-device kontrolü | Custom (`crossdev`) | Farklı filesystem'lara geçişi traversal seviyesinde engelleme. Multi-root path desteği dahil. dua-cli referans. |
| Path handling | `gix-path` | Performanslı path canonicalization (realpath). dua-cli kullanıyor. |
| Hashing (opsiyonel) | `xxhash-rust` | Duplicate dosya tespiti için hızlı hash. |
| Cancel desteği | `tokio_util::CancellationToken` veya `Arc<AtomicBool>` | Taramayı GUI'den iptal edebilme. |
| Progress iletişimi | `crossbeam::channel` veya `tokio::sync::mpsc` | Engine → GUI arası streaming progress. |
| Logging | `log` + `tracing` | Panic'ler dahil tüm hataları yakala. GUI modunda panic kaybolmasın. |

---

## 4. Temel Engine Flow

```
1. Kullanıcı scan(paths, options) çağırır — birden fazla root path desteklenir
2. Her root path'in device_id'si ayrı ayrı alınır (multi-root cross-fs desteği)
3. jwalk::WalkDirGeneric başlatılır:
   - follow_links(false) — GÜVENLİK: symlink takip etme
   - skip_hidden(false) — gizli dosyalar da dahil
   - process_read_dir callback'i:
     a. Cross-filesystem kontrolü (entry device_id ≠ root device_id → skip)
        — Multi-root path durumunda: her root kendi device_id'sini taşır
     b. Ignore dirs filtresi (canonicalized path kontrolü, ignore edilen path'ler log'lanır)
     c. Metadata preload — symlink_metadata() kullan, metadata() DEĞİL
4. Her entry için:
   - Boyut: default "size on disk" (block allocation), opsiyonel "apparent size" (file content)
   - Dizin inode boyutu dahil et (~4KB) — boş dizinler de yer kaplar
   - Hard link kontrolü: (inode, device_id) çifti olarak HashSet'te takip et
   - Eğer daha önce görüldüyse → boyutu sayma (çift sayım engeli)
   - Broken symlink'ler: görünür yap, boyut 0, silinebilir olsun
   - Tree'ye ekle: slotmap'te node oluştur, parent'a bağla
   - Parent chain boyunca boyutları yukarı doğru güncelle
5. Progress: her N entry'de veya her T milisaniyede bir channel üzerinden GUI'ye gönder:
   - Taranan dosya/dizin sayısı
   - Toplam bulunan boyut
   - Mevcut path (hangi dizinde)
   - Hata sayısı
   - Geçen süre
6. Tarama bitince: Tree yapısını döndür
7. Silme: Kullanıcı node seçer → trash crate ile OS-native çöp kutusuna gönder
   — trash, rm'den çoğu durumda DAHA HIZLI (dua-cli deneyimi, rename vs recursive unlink)
   — Symlink silmede: symlink'i olduğu gibi sil, resolve etme
   — Broken symlink: normal şekilde silinebilir olmalı
```

### Flow Diyagramı

```
scan(paths, opts)
       │
       ▼
  for each root: device_id = get_device(path)
       │
       ▼
  jwalk::WalkDirGeneric
       │
       ├──► process_read_dir callback
       │         │
       │         ├── cross-fs check (device_id, multi-root aware)
       │         ├── ignore dirs check (canonicalized, logged)
       │         └── symlink_metadata() preload (metadata() DEĞİL)
       │
       ▼
  for each entry ──────────────────────┐
       │                               │
       ├── size = disk_usage (default)  │
       │         OR apparent_size       │
       ├── dir inode size dahil         │
       ├── broken symlink? → size=0     │
       ├── hard_link? (inode,dev) set   │
       ├── tree.insert(entry)           │
       ├── parent.size += size          │
       └── progress.send() (throttled) ─┘
       │
       ▼
  return ScanResult { tree, stats, errors }
```

---

## 5. dua-cli'den Öğrenilen Kritik Dersler

Bu bilgiler dua-cli'nin 5+ yıl ve 1,063+ commit boyunca acı çekerek öğrendiği şeyler. CHANGELOG, DeepWiki, GitHub Issues ve Release Notes analizinden çıkarıldı. Bu derslerin her biri production'da keşfedilen gerçek bug veya performans sorunudur.

### 5.1 macOS Apple Silicon Thread Hikayesi (Üç Aşamalı)

Bu hikaye önemli çünkü "doğru" cevap zaman içinde değişti:

**Aşama 1 — Sorun keşfi:** Tüm CPU core'larını kullanınca performans çöktü. 16 thread ile 4.1 saniye süren iş, 3 thread ile 550ms'e düştü. Apple Silicon'ın IO subsystem'i efficiency core'larda kötü performans veriyordu.

**Aşama 2 — İlk fix (v2.14.x):** macOS'ta default thread sayısı 3'e sabitlendi. `num_cpus::get_physical()` ile sadece performance core'lar kullanıldı.

**Aşama 3 — Handbrake kaldırıldı (v2.19.0):** jwalk traversal'ı optimize edildikten sonra user-space'de çok fazla zaman harcamak sorunu ortadan kalktı. Thread limiti kaldırıldı ve M1 makinelerde tam performans geri geldi.

**Bizim çözümümüz:** Thread sayısını configurable yap, platform-aware default'larla. macOS'ta benchmark yapana kadar `num_cpus::get_physical()` ile başla, ama hard-code etme. `ScanOptions.threads` ile override edilebilsin. jwalk versiyonu kritik — daha yeni jwalk'larda limit gerekmeyebilir.

### 5.2 jwalk Versiyon Krizleri (Birden Fazla)

Bu bir kez değil, birden fazla kez oldu:

**Kriz 1 — v0.5.2 yanked:** jwalk 0.5.2 crates.io'dan geri çekildi. cargo install yapan herkesin build'i kırıldı. dua-cli acil olarak jwalk 0.6'ya geçti.

**Kriz 2 — v0.7+ bellek patlaması:** jwalk 0.7+ streaming yerine tüm dosyaları belleğe aldı. dua-cli aniden yavaşladı, bellek patladı, responsive hissi kayboldu. 0.8.1 ile düzeldi.

**Bizim çözümümüz:** `jwalk = "=0.8.1"` olarak exact version kilitle. Minor version bump bile tehlikeli. Her güncelleme öncesi: bellek profiling + streaming davranış testi + benchmark yap.

### 5.3 Symlink — Üç Ayrı Güvenlik Sorunu

Symlink'ler dua-cli'nin en çok bug ürettiği alan:

**Bug 1 — Silme sırasında dizin kaybı (KRİTİK):** Traversal symlink'leri takip etti. Silme işleminde symlink'in gösterdiği asıl dizin silindi. Kullanıcılar farkında olmadan başka lokasyondaki dosyalarını kaybetti. `symlink_metadata()` kullanılmadığı için `metadata()` symlink'i resolve ediyordu.

**Bug 2 — CWD symlink edge case:** Eğer symlink current working directory'nin içindeyse ve dua argümansız çalıştırılırsa, her CWD entry'si ayrı root path olarak işleniyordu. Bu durumda symlink'ler takip ediliyordu.

**Bug 3 — Broken symlink'ler görünmüyordu:** Kırık symlink'ler (hedefi olmayan) traversal'da atlanıyordu. Kullanıcı bunları göremiyordu, silemiyordu. Disk alanı raporunda eksik kalıyordu.

**Bizim çözümümüz:**
- `follow_links(false)` — zorunlu, hiçbir koşulda değiştirme
- `symlink_metadata()` kullan, `std::fs::metadata()` asla kullanma — bu ikisi arasındaki fark hayati
- Broken symlink'leri tree'de göster, boyut = 0, silinebilir olsun
- Silme işleminde symlink path'ini resolve etme, olduğu gibi sil
- Root path olarak verilen symlink'lere özel handling: canonicalize edip uyar

### 5.4 Cross-Filesystem — İki Ayrı Sorun

**Sorun 1 — Sadece filtreleme yetmez:** `-x` flag'i başta sadece sonuçları filtreliyordu ama traversal yine de tüm filesystem'ları tarıyordu. NFS/SMB mount'ları gereksiz yere taranıyordu, kullanıcı "neden bu kadar yavaş?" diyordu. v2.19.2'de düzeltildi.

**Sorun 2 — Multi-root path:** `dua -x path-FS1/ path-FS2/` gibi birden fazla root path verildiğinde, cross-fs kontrolü CWD'nin filesystem'ına göre yapılıyordu. Her root kendi filesystem'ında kalmalıydı.

**Bizim çözümümüz:** Kontrolü `process_read_dir` callback'inde yap — traversal seviyesinde engelle. Her root path kendi `device_id`'sini taşısın. `scan()` fonksiyonu birden fazla root kabul etsin.

### 5.5 Hard Link Çift Sayım

**Ne oldu:** Hard link takibi sadece inode ile yapılıyordu. Birden fazla filesystem'a yayılan taramada farklı filesystem'lardaki aynı inode numaralı dosyalar karıştı.

**Bizim çözümümüz:** `(inode, device_id)` çifti olarak takip et. `HashSet<(u64, u64)>` kullan. Hard link sayma opsiyonel olsun (`count_hard_links` flag).

### 5.6 Boyut Hesaplama — Üç Farklı Hata

**Hata 1 — Apparent size default idi:** Başta apparent size (dosya içerik boyutu) gösteriliyordu. Ama kullanıcılar disk alanını kurtarmak istiyor — bunun için "size on disk" (block allocation) gerekiyor. Küçük dosyalar bile en az 4KB (bir block) kaplar. v2.3+ ile default değiştirildi.

**Hata 2 — Dizin inode boyutu atlanıyordu:** Dizinlerin kendisi de inode kaplar (~4KB). Milyonlarca boş dizin olan yapılarda bu ciddi fark yaratır. Geç eklendi (PR #284).

**Hata 3 — Windows'ta dizin boyutları 0 görünüyordu:** Windows interactive mode'da dizin boyutları 0 byte olarak gösteriliyordu. Platform-specific metadata farkı.

**Bizim çözümümüz:**
- Default: "size on disk" (block allocation) — `du` uyumlu
- Apparent size opsiyonel flag ile
- Dizin inode boyutlarını her zaman dahil et
- Windows'ta `metadata().len()` + platform-specific block size hesapla
- Her platform için boyut hesaplama unit test'i yaz

### 5.7 Ignore Dirs Path Sorunu

**Ne oldu:** `--ignore-dirs` relative path olarak çalışıyordu. Kullanıcılar sezgisel olarak absolute path veriyordu ama çalışmıyordu. Performans için canonicalization yapılmamıştı.

**Bizim çözümümüz:** Ignore path'leri her zaman canonicalize et (`gix-path::realpath` — performanslı versiyon). Hem relative hem absolute kabul et. Ignored path'leri log'a yaz (debug için).

### 5.8 petgraph Tree Bottleneck

**Ne oldu:** petgraph u32 index kullanıyor. Teorik max ~4.3 milyar node ama pratikte 1M entry = 60MB RAM. Daha kritik olarak: Issue #224'te görüldüğü gibi, milyonlarca dosyalı remote SMB share taramalarında tree building (petgraph insertion) single-core CPU'yu doyuruyordu — 500 entry/saniyede tıkanıyordu. IO beklerken bile CPU %110'da.

**Bizim çözümümüz:** petgraph kullanma. `slotmap` veya custom arena allocator ile flat tree yap. O(1) insertion, cache-friendly bellek layout, lock-free okuma.

### 5.9 trash Crate Tuzakları

**Tuzak 1 — chrono UB:** trash crate'in eski versiyonları chrono'ya bağımlıydı. chrono'nun localtime desteği undefined behavior'a neden olabiliyordu. dua-cli v2.17.8'de chrono dependency tree'den tamamen çıkartıldı.

**Tuzak 2 — FreeBSD desteği yok:** trash crate FreeBSD'yi desteklemiyor. dua-cli bunu feature gate arkasına aldı (`trash-command` feature).

**Tuzak 3 — trash rm'den hızlı:** Sürpriz: birçok durumda trash'e gönderme, rm ile silmeden daha hızlı. Çünkü trash sadece dosyayı taşır (rename), rm ise recursive unlink yapıyor.

**Bizim çözümümüz:** trash'i feature gate arkasına al. chrono dependency'si olmayan versiyon kullan (veya kontrol et). Platform desteğini runtime'da kontrol et.

### 5.10 Progress ve Panic Handling

**Sorun 1 — Main thread sleep:** Bir bug'da arka plan thread'i için yazılan 1 saniyelik sleep yanlışlıkla main thread'e kaçtı. Uygulama her başlatmada 1 saniye donuyordu.

**Sorun 2 — Panic kaybolması:** GUI/TUI modunda panic mesajları terminal'e yazılamıyordu çünkü TUI ekranı kapatıyordu. Kullanıcı uygulamanın neden çöktüğünü göremiyordu. `--log-file` ile panic'ler dosyaya yönlendirildi.

**Bizim çözümümüz:**
- Engine thread'lerinde `catch_unwind` + log
- Panic hook set et — headless modda bile panic bilgisi kaybolmasın
- Thread spawn'larını dikkatli yap — main thread'e kod kaçmasın
- Progress channel'da timeout koy — deadlock'u engelle

### 5.11 Logical vs Physical Core Performansı

**Ne oldu:** Bir noktada dua-cli sadece physical core kullanıyordu. Sonra tüm logical core'lara (hyperthreading dahil) geçtiklerinde interactive mode 2x hızlandı. IO-bound iş için hyperthreading gerçek fayda sağlıyor.

**Bizim çözümümüz:** Default olarak `num_cpus::get()` (logical) kullan, `num_cpus::get_physical()` değil. macOS'ta özel davranış (5.1'deki gibi). Configurable olsun.

---

## 6. Mimari Kararlar Özeti

| Karar | dua-cli Yaklaşımı | Bizim Yaklaşımımız | Neden |
|-------|-------------------|-------------------|-------|
| Tree yapısı | petgraph (directed graph, u32) | slotmap / arena | u32 limiti yok, CPU bottleneck yok, daha az RAM |
| Progress | AtomicBool + Throttle | channel-based streaming | GUI'ye gerçek zamanlı veri akışı |
| Thread sayısı | Platform-hardcoded → sonra kaldırıldı | Configurable, platform-aware default | macOS hikayesi üç aşamalı |
| Metadata | Karışık metadata/symlink_metadata | Her yerde `symlink_metadata()` | Symlink güvenlik açığı |
| Symlink | follow_links(false) | follow_links(false) + broken symlink visibility | 3 ayrı symlink bug'u |
| Cross-fs | Traversal seviyesinde engel (v2.19.2+) | Aynı — process_read_dir'de device_id check, multi-root | Performans + doğruluk |
| Hard link | (inode, device_id) çifti | Aynı | Multi-filesystem doğruluğu |
| Boyut default | Size on disk (v2.3+) | Size on disk + dizin inode dahil | Kullanıcı disk alanı kurtarmak istiyor |
| Silme | trash (feature gated) | trash (feature gated, chrono-free) | trash > rm performans, UB riski |
| API | TUI'ya bağlı, pub(crate) | Headless lib.rs, temiz public API | GUI-agnostic |
| Cancel | Yok | CancellationToken | Kullanıcı taramayı durdurabilmeli |
| jwalk versiyonu | 0.8.1 | 0.8.1 (exact version lock) | İki ayrı versiyon krizi |
| Panic handling | --log-file ile | catch_unwind + panic hook | Headless'ta panic kaybolmasın |
| Core tipi | Physical → logical → platform-aware | Logical default, macOS dikkat | IO-bound iş için HT faydalı |

---

## 7. Public API Taslağı

```rust
// scan başlat — birden fazla root path destekle
pub fn scan(paths: &[&Path], options: ScanOptions) -> ScanHandle;

// ScanOptions
pub struct ScanOptions {
    pub threads: Option<usize>,          // None = platform-aware default (logical cores)
    pub apparent_size: bool,             // false = size on disk (default), true = file content size
    pub count_hard_links: bool,          // hard link'leri ayrı say
    pub cross_filesystems: bool,         // farklı filesystem'lara geç
    pub ignore_dirs: Vec<PathBuf>,       // atlanacak dizinler (auto-canonicalized)
    pub include_dir_inode_size: bool,    // dizin inode boyutlarını dahil et (default: true)
}

// ScanHandle — async sonuç + progress stream
pub struct ScanHandle {
    pub progress: Receiver<ScanProgress>,  // streaming progress
    pub result: JoinHandle<ScanResult>,    // final sonuç
    pub cancel: CancellationToken,         // iptal
}

// Progress bilgisi
pub struct ScanProgress {
    pub entries_scanned: u64,
    pub total_size: u128,
    pub current_path: PathBuf,
    pub errors: u64,
    pub elapsed: Duration,
}

// Tarama sonucu
pub struct ScanResult {
    pub tree: FileTree,                    // hiyerarşik ağaç
    pub stats: ScanStats,                  // toplam istatistikler
    pub errors: Vec<ScanError>,            // tarama sırasında oluşan hatalar
}

// Tree node
pub struct FileNode {
    pub name: OsString,
    pub size: u128,                        // size on disk veya apparent (config'e göre)
    pub entry_type: EntryType,             // File, Directory, Symlink, BrokenSymlink
    pub children: Vec<NodeId>,
    pub parent: Option<NodeId>,
    pub is_hard_link: bool,
}

// EntryType — broken symlink ayrı tip
pub enum EntryType {
    File,
    Directory,
    Symlink { target: PathBuf },
    BrokenSymlink,                         // hedefi olmayan symlink
}

// Silme
pub fn delete_nodes(nodes: &[NodeId], tree: &FileTree) -> Result<DeleteResult, DeleteError>;
```

---

## 8. Test Örnekleri (examples/)

Crate'in içine `examples/` dizini ekle. GUI yok, sadece terminal'den çalıştırıp engine'in doğru çalıştığını görmek için.

### examples/basic_scan.rs

```rust
//! Basit tarama testi
//! cargo run --example basic_scan -- /home/kullanici/Documents

use disk_scanner::{scan, ScanOptions};
use std::path::Path;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let paths = vec![Path::new(&path)];
    
    let options = ScanOptions::default(); // size on disk, logical cores, vs
    let handle = scan(&paths.iter().map(|p| p.as_ref()).collect::<Vec<_>>(), options);

    // Progress'i canlı izle
    let progress_thread = std::thread::spawn({
        let progress = handle.progress.clone();
        move || {
            while let Ok(p) = progress.recv() {
                eprint!("\r{} dosya tarandı | {} | {:.1}s",
                    p.entries_scanned,
                    format_size(p.total_size),
                    p.elapsed.as_secs_f64(),
                );
            }
            eprintln!(); // son satır
        }
    });

    // Sonucu bekle
    let result = handle.result.join().unwrap().unwrap();
    progress_thread.join().unwrap();

    // Özet
    println!("\n=== Tarama Tamamlandı ===");
    println!("Toplam: {}", format_size(result.stats.total_size));
    println!("Dosya: {}", result.stats.file_count);
    println!("Dizin: {}", result.stats.dir_count);
    println!("Hata: {}", result.errors.len());

    // En büyük 10 entry
    println!("\n--- En Büyük 10 ---");
    let mut entries: Vec<_> = result.tree.iter().collect();
    entries.sort_by(|a, b| b.size.cmp(&a.size));
    for entry in entries.iter().take(10) {
        println!("  {} {}", format_size(entry.size), entry.name.to_string_lossy());
    }
}

fn format_size(bytes: u128) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    for unit in UNITS {
        if size < 1024.0 { return format!("{:.1} {}", size, unit); }
        size /= 1024.0;
    }
    format!("{:.1} PB", size)
}
```

### examples/delete_test.rs

```rust
//! Silme testi — SADECE temp dizinde çalıştır!
//! cargo run --example delete_test

use disk_scanner::{scan, delete_nodes, ScanOptions};
use std::fs;
use std::path::Path;

fn main() {
    // Güvenli temp dizin oluştur
    let tmp = tempfile::tempdir().unwrap();
    let test_dir = tmp.path().join("test_data");
    fs::create_dir_all(&test_dir).unwrap();
    
    // Test dosyaları
    fs::write(test_dir.join("big.txt"), vec![0u8; 1_000_000]).unwrap();
    fs::write(test_dir.join("small.txt"), "hello").unwrap();
    
    // Tara
    let paths = vec![test_dir.as_path()];
    let handle = scan(&paths.iter().map(|p| p.as_ref()).collect::<Vec<_>>(), ScanOptions::default());
    let result = handle.result.join().unwrap().unwrap();
    
    println!("Tarama: {} dosya, {} toplam", result.stats.file_count, result.stats.total_size);
    
    // big.txt'yi bul ve sil (trash'e gönder)
    if let Some(node) = result.tree.find_by_name("big.txt") {
        println!("Siliniyor: big.txt ({} bytes)", node.size);
        let delete_result = delete_nodes(&[node.id], &result.tree).unwrap();
        println!("Silindi: {} dosya trash'e gönderildi", delete_result.deleted_count);
    }
}
```

### Hızlı Test Komutları

```bash
# Engine'i build et
cd disk-scanner
cargo build

# Mevcut dizini tara
cargo run --example basic_scan -- .

# Home dizinini tara
cargo run --example basic_scan -- ~

# Büyük bir dizini tara (performans testi)
cargo run --example basic_scan -- /

# Silme testini çalıştır (güvenli, temp dizinde)
cargo run --example delete_test

# Unit testleri çalıştır
cargo test

# Belirli modülü test et
cargo test tree::
cargo test hardlinks::
cargo test symlinks::
```

---

## 9. Cursor Prompt'u

Aşağıdaki prompt'u Cursor'a ver. Projeyi clone'layıp referans alması ve ardından clean room implementation yapması için yazıldı. Bu prompt'u verirken bu belgenin tamamını da context olarak ekle.

---

**Prompt başlangıcı:**

Bir disk alan analiz engine'i yazacağız. Rust ile headless bir kütüphane (crate) olacak, hiçbir TUI/CLI/GUI bağımlılığı olmayacak. Adı `disk-scanner`.

Önce şu projeyi clone'la ve kaynak kodunu oku (fork etmeyeceğiz, sadece referans):
```
git clone https://github.com/Byron/dua-cli.git
```

Özellikle şu dosyaları oku ve engine flow'unu anla:
- `src/common.rs` — WalkOptions, ByteFormat, Throttle, cross-filesystem handling
- `src/traverse.rs` — EntryData, Tree yapısı (petgraph), TreeIndex, boyut hesaplama
- `src/crossdev.rs` — Cross-device detection
- `Cargo.toml` — dependency'ler ve feature flag'ler

Ayrıca şu DeepWiki sayfasını da oku:
- https://deepwiki.com/Byron/dua-cli

Kodu kopyalama, mantığını anla. Sonra aşağıdaki spec'e göre sıfırdan `disk-scanner` crate'ini oluştur.

### Crate Yapısı

```
disk-scanner/
├── Cargo.toml
├── examples/
│   ├── basic_scan.rs   # cargo run --example basic_scan -- /path
│   └── delete_test.rs  # cargo run --example delete_test (temp dizinde güvenli test)
├── src/
│   ├── lib.rs          # Public API — scan(), delete_nodes()
│   ├── scanner.rs      # jwalk ile paralel tarama
│   ├── tree.rs         # slotmap tabanlı file tree
│   ├── size.rs         # Boyut hesaplama (apparent vs disk usage, dizin inode dahil)
│   ├── hardlinks.rs    # (inode, device_id) takibi
│   ├── crossdev.rs     # Cross-filesystem detection (multi-root aware)
│   ├── symlinks.rs     # Symlink handling (broken, CWD edge case)
│   ├── delete.rs       # trash crate ile silme (feature gated)
│   ├── progress.rs     # Channel-based progress streaming
│   ├── platform.rs     # Platform-specific ayarlar (thread sayısı, boyut hesaplama)
│   └── errors.rs       # Error types, panic handling
```

### Kullanılacak Dependency'ler

```toml
[dependencies]
jwalk = "=0.8.1"        # EXACT version — 5.2'deki açıklamaya bak, versiyon kilidi zorunlu
slotmap = "1.0"
rayon = "1.10"
sysinfo = "0.33"
crossbeam-channel = "0.5"
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
gix-path = "0.10"
num_cpus = "1.16"
log = "0.4"
thiserror = "2.0"

[dependencies.trash]
version = "5.2"
optional = true          # FreeBSD desteği yok, feature gate arkasında

[features]
default = ["trash-support"]
trash-support = ["trash"]

[dev-dependencies]
tempfile = "3.14"
```

### Engine Flow

1. `scan(paths, options)` çağrılır — birden fazla root path desteklenir
2. Her root path'in device_id'si ayrı ayrı alınır (multi-root cross-fs desteği)
3. `jwalk::WalkDirGeneric` başlatılır:
   - `follow_links(false)` — KRİTİK GÜVENLİK, asla true yapma
   - `skip_hidden(false)`
   - `process_read_dir` callback'inde:
     - Cross-filesystem kontrolü: entry'nin device_id'si ≠ root device_id ise → skip (traversal seviyesinde engelle, sadece filtreleme değil)
     - Ignore dirs: canonicalized path ile kontrol et (`gix-path::realpath`). İgnore edilen path'leri log'la.
     - Metadata preload: `symlink_metadata()` kullan, `std::fs::metadata()` ASLA KULLANMA — metadata() symlink'i resolve eder, güvenlik açığı yaratır
4. Her entry için:
   - Boyut DEFAULT olarak "size on disk" (block allocation), opsiyonel apparent size
   - Dizin inode boyutunu dahil et (~4KB per dir) — boş dizinler de yer kaplar
   - Broken symlink: `symlink_metadata()` başarılı ama hedef yok → `EntryType::BrokenSymlink`, size=0, tree'de görünür ve silinebilir
   - Hard link: `(inode, device_id)` çifti olarak `HashSet`'te takip, daha önce görüldüyse boyutu sayma
   - Tree'ye ekle: slotmap'te node oluştur, parent'a bağla
   - Parent chain boyunca size'ları yukarı güncelle
5. Progress: `crossbeam::channel` üzerinden her 250ms'de bir gönder — entries_scanned, total_size, current_path, errors, elapsed
6. Cancel: `Arc<AtomicBool>` ile tarama iptal edilebilir, jwalk iteration'ı durdurulur
7. Silme: `trash::delete()` ile OS-native çöp kutusuna gönder (trash genelde rm'den daha hızlı — sadece rename yapıyor)
   - Symlink silme: path'i resolve etme, symlink'i olduğu gibi sil
   - Broken symlink: normal şekilde silinebilir olmalı

### Kritik Kurallar (dua-cli'nin 5+ yılda öğrendiği hatalar)

Bu kuralların her biri gerçek production bug'larından çıkmıştır. Belgenin "dua-cli'den Öğrenilen Kritik Dersler" bölümünü detaylar için oku.

1. **macOS thread limiti (3 aşamalı hikaye):** Apple Silicon'da thread limiti başta gerekli idi (16t=4.1s vs 3t=550ms), sonra jwalk iyileştirmeleriyle kaldırıldı (v2.19.0). Thread sayısını configurable yap, platform-aware default'larla. Default: logical core sayısı, macOS'ta benchmark yapana kadar physical core.

2. **jwalk versiyonu (birden fazla kriz):** jwalk 0.5.2 yanked oldu → build'ler kırıldı. jwalk 0.7+ streaming'i bozdu → bellek patladı. `jwalk = "=0.8.1"` exact version lock ZORUNLU. Minor bump bile test et.

3. **Symlink güvenliği (3 ayrı bug):**
   - `follow_links(false)` zorunlu — aksi halde silme sırasında yanlış dizinler silinir
   - `symlink_metadata()` kullan, `metadata()` ASLA — metadata() symlink'i resolve eder
   - Broken symlink'leri görünür yap ve silinebilir kıl
   - CWD'deki symlink'lere dikkat: root path olarak symlink verilirse canonicalize et

4. **Cross-filesystem (2 ayrı sorun):** Kontrolü `process_read_dir` callback'inde yap — sadece sonuçları filtrelemek yetmez, yavaş NFS/SMB mount'ları taranır. Multi-root path'te her root kendi device_id'sini taşısın.

5. **Hard link:** Sadece inode takibi yetmez. Farklı filesystem'larda aynı inode numarası olabilir. `(inode, device_id)` çifti kullan.

6. **Boyut hesaplama (3 hata):**
   - Default "size on disk" olmalı, apparent size değil — kullanıcı disk alanı kurtarmak istiyor
   - Dizin inode boyutlarını dahil et (~4KB) — boş dizinler de yer kaplar
   - Windows'ta dizin boyutları platform-specific — ayrı test yaz

7. **Ignore dirs:** Path'leri canonicalize et (`gix-path::realpath`). İgnore edilen path'leri log'la (debug için).

8. **petgraph kullanma:** u32 node limiti var, bellek verimsiz. Daha önemlisi: milyonlarca dosyada tree building single-core CPU bottleneck oluşturuyor (Issue #224). slotmap ile flat tree yap.

9. **trash crate dikkat:**
   - chrono bağımlılığı olan versiyonlarda undefined behavior riski var — dependency tree'yi kontrol et
   - FreeBSD desteği yok — feature gate arkasına al
   - trash çoğu durumda rm'den hızlı (rename vs recursive unlink)

10. **Panic handling:** GUI/headless modda panic mesajları kaybolur. `catch_unwind` + custom panic hook + log file zorunlu.

11. **Thread dikkat:** Main thread'e yanlışlıkla background kod kaçabilir (dua-cli'de 1s sleep bug'u). Thread spawn'ları dikkatli yap.

12. **Core tipi:** IO-bound iş için logical core (hyperthreading dahil) physical'dan 2x hızlı. Default: `num_cpus::get()` (logical). macOS'ta özel davranış.

### Public API

```rust
pub fn scan(paths: &[&Path], options: ScanOptions) -> ScanHandle;

pub struct ScanOptions {
    pub threads: Option<usize>,           // None = platform-aware default
    pub apparent_size: bool,              // default: false (size on disk)
    pub count_hard_links: bool,
    pub cross_filesystems: bool,
    pub ignore_dirs: Vec<PathBuf>,
    pub include_dir_inode_size: bool,     // default: true
}

pub struct ScanHandle {
    pub progress: crossbeam_channel::Receiver<ScanProgress>,
    pub result: std::thread::JoinHandle<Result<ScanResult, ScanError>>,
    pub cancel: Arc<AtomicBool>,
}

pub struct ScanProgress {
    pub entries_scanned: u64,
    pub total_size: u128,
    pub current_path: PathBuf,
    pub errors: u64,
    pub elapsed: Duration,
}

pub struct ScanResult {
    pub tree: FileTree,
    pub stats: ScanStats,
    pub errors: Vec<ScanError>,
}

pub enum EntryType {
    File,
    Directory,
    Symlink { target: PathBuf },
    BrokenSymlink,
}

pub fn delete_nodes(nodes: &[NodeId], tree: &FileTree) -> Result<DeleteResult, DeleteError>;
```

### Test Gereksinimleri

- Birim testler: her modül için
- Entegrasyon testi: temp dizin oluştur, bilinen yapıda dosyalar yaz, tara, boyutları doğrula
- Hard link testi: aynı dosyaya birden fazla hard link oluştur, çift sayılmadığını doğrula
- Broken symlink testi: kırık symlink oluştur, tree'de görünür olduğunu ve silinebilir olduğunu doğrula
- Cross-filesystem testi: (mümkünse tmpfs mount ile)
- Multi-root path testi: farklı filesystem'lardaki iki path'i aynı anda tara
- Cancel testi: büyük dizin taramasını yarıda iptal et, temiz kapanma doğrula
- macOS thread testi: cfg(target_os = "macos") ile thread sayısının uygun olduğunu doğrula
- Boyut testi: küçük dosyaların block allocation'ını doğrula (1 byte dosya = 4KB disk)
- Dizin inode testi: boş dizinin boyut > 0 olduğunu doğrula
- Windows testi: dizin boyutlarının 0 olmadığını doğrula
- Panic testi: engine thread'inde panic olduğunda bilginin kaybolmadığını doğrula
- Symlink metadata testi: symlink'in kendisinin boyutunun gösterildiğini, hedefin boyutunun değil doğrula

Hiçbir TUI, CLI argüman parser (clap vb), veya terminal rendering dependency'si olmasın. Bu saf bir kütüphane. `lib.rs`'den export edilen public API dışında hiçbir şey expose etme.

**Prompt sonu.**

---

*Bu belge engine tasarım kararlarını, referans kaynakları ve uygulama planını içerir. GUI planlaması ayrı bir belge olarak hazırlanacak.*
