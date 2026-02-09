use disk_scanner::{scan, ScanOptions};
use std::path::PathBuf;

#[test]
fn supports_multiple_roots_with_independent_contexts() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root_a = temp.path().join("root-a");
    let root_b = temp.path().join("root-b");
    std::fs::create_dir_all(&root_a).expect("create a");
    std::fs::create_dir_all(&root_b).expect("create b");
    std::fs::write(root_a.join("a.txt"), b"a").expect("write a");
    std::fs::write(root_b.join("b.txt"), b"b").expect("write b");

    let roots = vec![root_a.as_path(), root_b.as_path()];
    let result = scan(
        &roots,
        ScanOptions {
            apparent_size: true,
            include_dir_inode_size: false,
            cross_filesystems: false,
            ..ScanOptions::default()
        },
    )
    .result
    .join()
    .expect("join")
    .expect("scan");

    let names: Vec<PathBuf> = result
        .tree
        .iter()
        .filter_map(|n| result.tree.resolve_path(n.id))
        .collect();

    assert!(names.iter().any(|p| p.ends_with("root-a/a.txt")));
    assert!(names.iter().any(|p| p.ends_with("root-b/b.txt")));
}
