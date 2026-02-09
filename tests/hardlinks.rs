use disk_scanner::{scan, ScanOptions};

#[cfg(unix)]
#[test]
fn does_not_double_count_hardlinks_by_default() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");

    let original = root.join("original.txt");
    let alias = root.join("alias.txt");
    std::fs::write(&original, b"hello world").expect("write");
    std::fs::hard_link(&original, &alias).expect("hard link");

    let roots = vec![root.as_path()];

    let dedup = scan(
        &roots,
        ScanOptions {
            apparent_size: true,
            include_dir_inode_size: false,
            count_hard_links: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    let counted = scan(
        &roots,
        ScanOptions {
            apparent_size: true,
            include_dir_inode_size: false,
            count_hard_links: true,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    assert_eq!(dedup.stats.total_size, 11);
    assert_eq!(counted.stats.total_size, 22);
}
