use disk_scanner::{scan, ScanError, ScanOptions};
use std::sync::atomic::Ordering;

#[test]
fn cancellation_stops_scan() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");

    for i in 0..20_000_u32 {
        std::fs::write(root.join(format!("f{i}.txt")), b"x").expect("write file");
    }

    let roots = vec![root.as_path()];
    let handle = scan(&roots, ScanOptions::default());
    handle.cancel.store(true, Ordering::Relaxed);

    let result = handle.result.join().expect("join");
    assert!(matches!(result, Err(ScanError::Cancelled)));
}
