use disk_scanner::{scan, ScanOptions};

#[test]
fn scans_known_structure() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(root.join("a")).expect("create dir");
    std::fs::write(root.join("a/file1.txt"), b"hello").expect("write");
    std::fs::write(root.join("file2.txt"), b"world!").expect("write");

    let roots = vec![root.as_path()];
    let handle = scan(
        &roots,
        ScanOptions {
            apparent_size: true,
            include_dir_inode_size: false,
            ..ScanOptions::default()
        },
    );

    let result = handle.result.join().expect("join").expect("scan");

    assert_eq!(result.stats.file_count, 2);
    assert!(result.stats.dir_count >= 2);
    assert_eq!(result.stats.total_size, 11);
}
