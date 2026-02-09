use disk_scanner::{scan, ScanOptions};

#[test]
fn size_on_disk_is_default() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");

    std::fs::write(root.join("tiny.bin"), [7_u8]).expect("write tiny");

    let roots = vec![root.as_path()];

    let disk = scan(
        &roots,
        ScanOptions {
            apparent_size: false,
            include_dir_inode_size: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    let apparent = scan(
        &roots,
        ScanOptions {
            apparent_size: true,
            include_dir_inode_size: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    assert_eq!(apparent.stats.total_size, 1);
    assert!(disk.stats.total_size >= apparent.stats.total_size);
}
