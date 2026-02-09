# API Reference

Bu dokuman `disk-scanner` crate'inin public API yuzeyini ozetler.

## 1. Core Scan API

### `scan(paths: &[&Path], options: ScanOptions) -> ScanHandle`

Asenkron taramayi background thread'de baslatir.

### `ScanOptions`

- `threads: Option<usize>`
- `apparent_size: bool`
- `count_hard_links: bool`
- `cross_filesystems: bool`
- `ignore_dirs: Vec<PathBuf>`
- `include_dir_inode_size: bool`

### `ScanHandle`

- `progress: Receiver<ScanProgress>`
- `result: JoinHandle<Result<ScanResult, ScanError>>`
- `cancel: Arc<AtomicBool>`

### `ScanProgress`

- `entries_scanned: u64`
- `total_size: u128`
- `current_path: PathBuf`
- `errors: u64`
- `elapsed: Duration`

### `ScanResult`

- `tree: FileTree`
- `stats: ScanStats`
- `errors: Vec<ScanError>`

### `ScanStats`

- `total_size`
- `entries_scanned`
- `file_count`
- `dir_count`
- `symlink_count`
- `broken_symlink_count`
- `error_count`
- `elapsed`

## 2. Tree API

### `EntryType`

- `File`
- `Directory`
- `Symlink { target: PathBuf }`
- `BrokenSymlink`

### `FileTree` onemli metodlar

- `root_id()`
- `node(id)`
- `children_of(id)`
- `iter()`
- `resolve_path(id)`
- `find_by_name(name)`
- `total_size()`
- `remove_subtree(id)`

Not: `NodeId` runtime kimligidir. UI tarafina direkt tasinmasi onerilmez.

## 3. UI Facade API

### Tipler

- `StableId = u128`
- `UiSnapshot`
- `UiSnapshotMeta`
- `UiNodeRef`
- `UiNodeDto`
- `UiListOptions`
- `UiSortKey`
- `UiOrder`
- `EntryTypeDto`
- `UiErrorItem`
- `UiErrorKind`
- `UiDeleteSummary`

### Fonksiyonlar

- `build_ui_snapshot(&ScanResult) -> UiSnapshot`
- `list_children(&UiSnapshot, parent: StableId, &UiListOptions) -> Vec<UiNodeRef>`
- `get_node(&UiSnapshot, StableId) -> Option<UiNodeDto>`
- `resolve_stable_id(&UiSnapshot, StableId) -> Option<NodeId>`
- `delete_by_stable_ids(&[StableId], &mut UiSnapshot) -> Result<UiDeleteSummary, DeleteError>`
- `scan_errors_for_ui(&ScanResult, max: usize) -> Vec<UiErrorItem>`

## 4. Delete API

### `delete_nodes(nodes: &[NodeId], tree: &FileTree) -> Result<DeleteResult, DeleteError>`

OS trash'e gonderir.

### `DeleteResult`

- `deleted_count`
- `failed: Vec<DeleteFailure>`

### `DeleteFailure`

- `path`
- `message`

## 5. Volume / OS Usage API

### `get_volume_info(path: &Path) -> Result<VolumeInfo, VolumeError>`

Disk hacmi ve kullanimini OS seviyesinde alir.

### `compare_usage(scan: &ScanResult, volume: &VolumeInfo) -> UsageBreakdown`

Tarama sonucu ile OS degerlerini karsilastirir.

### `VolumeInfo`

- `queried_path`
- `mount_point`
- `name`
- `file_system`
- `total_bytes`
- `available_bytes`
- `used_bytes`
- `available_important_bytes`
- `available_opportunistic_bytes`

### `UsageBreakdown`

- `os_used_bytes`
- `scanned_bytes`
- `accounted_bytes`
- `system_and_restricted_bytes`
- `overlap_bytes`

## 6. Error API

### `ScanErrorKind`

- `InvalidInput`
- `PermissionDenied`
- `Io`
- `Cancelled`
- `Panic`

### `ScanError`

- `InvalidInput`
- `ThreadSpawn`
- `Io { path, source }`
- `Cancelled`
- `Panic`

Yardimci metodlar:

- `kind()`
- `path()`
- `is_permission_denied()`

### `DeleteError`

- `Unsupported`
- `NodePathUnavailable`

### Panic log hook

- `install_panic_log_hook(path)`

## 7. Feature Flags

- default: `trash-support`
- `trash-support` kapatilirsa delete API `Unsupported` doner.

## 8. Platform Davranislari

- macOS root scan'de firmlink duplicate riskini azaltmak icin implicit ignore uygulanir.
- Permission denied hatalari (ozellikle macOS) normal kabul edilir.
- UI'de `PermissionDenied` sayisi ve path listesi gosterilmelidir.

