use disk_scanner::{scan, EntryType, ScanOptions};

#[cfg(unix)]
#[test]
fn broken_symlink_is_visible_and_counted() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");

    let broken = root.join("broken-link");
    symlink(root.join("missing-target"), &broken).expect("create symlink");

    let roots = vec![root.as_path()];
    let result = scan(&roots, ScanOptions::default())
        .result
        .join()
        .expect("join")
        .expect("scan");

    assert_eq!(result.stats.broken_symlink_count, 1);
    assert!(result
        .tree
        .iter()
        .any(|n| matches!(n.entry_type, EntryType::BrokenSymlink)));
}
