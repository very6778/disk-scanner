# UI Integration Guide

Bu dokuman, `disk-scanner` engine'i bir UI (desktop/webview/native) ile baglamak icin gereken tum adimlari aciklar.

## 1. Hedef Mimari

Bu projede UI entegrasyonu **in-process** tasarlandi:

- UI process'i dogrudan `disk_scanner` crate'ini cagirir.
- Scanner sonucu `ScanResult` olarak gelir.
- UI tarafi dogrudan `NodeId` ile calismaz.
- UI, `StableId` tabanli facade API kullanir.

## 2. Temel Kavramlar

### 2.1 `NodeId` vs `StableId`

- `NodeId`: `slotmap` runtime kimligi, sadece ayni snapshot icinde gecerlidir.
- `StableId` (`u128`): path + entry type tabanli deterministik kimlik.
  - Ayni path tekrar taraninca ayni `StableId` uretilir.
  - Path degisirse (`rename/move`) `StableId` da degisir.

### 2.2 `UiSnapshot`

`build_ui_snapshot(&ScanResult)` ile olusturulur ve UI icin tek baglam olur:

- `root_ids()`: UI'de ilk acilacak node'lar
- `meta()`: toplam boyut, error sayisi, tarama adetleri
- `list_children()`: lazy list ve siralama
- `get_node()`: detay paneli verisi
- `delete_by_stable_ids()`: secili node'lari silip snapshot'i mutasyonla gunceller

## 3. End-to-End UI Akisi

1. `scan(paths, options)` ile taramayi baslat.
2. Progress stream'i UI progress bar'a bagla.
3. `ScanResult` gelince `build_ui_snapshot()` cagir.
4. Sol panelde root node'lari goster (`snapshot.root_ids()`).
5. Klasor tiklandiginda `list_children()` cagir.
6. Bir item secildiginde `get_node()` ile detay goster.
7. Silme aksiyonunda `delete_by_stable_ids()` cagir.
8. Donen `UiDeleteSummary` ile sadece etkilenen parent'lari yeniden ciz.

## 4. Ornek Entegrasyon

```rust
use disk_scanner::{
    build_ui_snapshot, list_children, scan, delete_by_stable_ids,
    ScanOptions, UiListOptions,
};
use std::path::Path;

let roots = vec![Path::new("/")];
let handle = scan(&roots, ScanOptions::default());

while let Ok(p) = handle.progress.recv() {
    // UI progress
    println!("{} {}", p.entries_scanned, p.total_size);
}

let result = handle.result.join().unwrap().unwrap();
let mut snapshot = build_ui_snapshot(&result);

let root = snapshot.root_ids()[0];
let children = list_children(&snapshot, root, &UiListOptions::default());

if let Some(first) = children.first() {
    let _summary = delete_by_stable_ids(&[first.id], &mut snapshot).unwrap();
}
```

## 5. `list_children` Kullanimi

`UiListOptions` ile UI listesi optimize edilir:

- `sort`: `Size | Name | ChildrenCount`
- `order`: `Asc | Desc`
- `limit`, `offset`: pagination/lazy loading
- `include_files`, `include_dirs`, `include_symlinks`: type filter

Varsayilan:

- `sort = Size`
- `order = Desc`
- tum tipler dahil

## 6. Silme Semantigi

`delete_by_stable_ids` su sekilde calisir:

1. StableId -> NodeId cozumler.
2. Parent-child secim cakismalarini normalize eder (parent seciliyse child ayrica silinmez).
3. `trash::delete()` ile dosyalari OS trash'e gonderir.
4. Basarili node'lari tree'den cikarir.
5. Parent size ve istatistikleri yeniden hesaplar.
6. `UiDeleteSummary` doner:
   - `deleted`
   - `failed`
   - `affected_ancestors`

Not:

- `failed` listesi path bazli gelir; UI bu listeyi toast/log panelinde gostermelidir.

## 7. Error ve Permission Gosterimi

Tarama hatalarini UI-dostu formata cevir:

- `scan_errors_for_ui(&scan_result, max)`
- `UiErrorKind`:
  - `InvalidInput`
  - `PermissionDenied`
  - `Io`
  - `Cancelled`
  - `Panic`

macOS tarafinda `PermissionDenied` sayisi normaldir (FDA verilmediyse daha fazla olur).

## 8. OS Kullanim Degeri ile UI Uyum

CleanMyMac benzeri dogru ust bilgi icin:

1. `get_volume_info(path)` cagir
2. `compare_usage(&scan_result, &volume)` ile breakdown al

UI'de su alanlari ayri goster:

- `OS used`
- `Scanned raw`
- `Accounted`
- `System/Restricted/Purgeable`
- `Overlap`

`Overlap > 0` ise bu deger alias/firmlink kaynakli olasi cift sayim farkini ifade eder.

## 9. Performans Notlari

- UI listesinde tum agaci tek seferde render etme.
- Her expand aksiyonunda sadece ilgili parent icin `list_children` cagir.
- Buyuk dizinlerde `limit/offset` kullan.
- `StableId`'yi UI state key'i olarak kullan (expanded, selected, focused).

## 10. Bilinen Sinirlar (V1)

- Real-time watcher yok (`notify` v2).
- Incremental rescan yok (tam scan).
- StableId path tabanli oldugu icin rename/move yeni ID uretir.

