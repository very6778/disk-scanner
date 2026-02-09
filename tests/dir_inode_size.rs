use disk_scanner::{scan, ScanOptions};

#[test]
fn empty_directory_has_non_zero_size_when_inode_included() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");

    let roots = vec![root.as_path()];

    let with_inode = scan(
        &roots,
        ScanOptions {
            include_dir_inode_size: true,
            apparent_size: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    let without_inode = scan(
        &roots,
        ScanOptions {
            include_dir_inode_size: false,
            apparent_size: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    assert!(with_inode.stats.total_size > 0);
    assert_eq!(without_inode.stats.total_size, 0);
}
