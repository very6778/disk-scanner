use disk_scanner::{delete_nodes, scan, ScanOptions};

fn main() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("delete-test");
    std::fs::create_dir_all(&root).expect("create root");

    let big = root.join("big.bin");
    std::fs::write(&big, vec![0_u8; 1_000_000]).expect("write big file");

    let roots = vec![root.as_path()];
    let result = scan(&roots, ScanOptions::default())
        .result
        .join()
        .expect("join")
        .expect("scan");

    let node = result
        .tree
        .find_by_name("big.bin")
        .expect("big.bin should exist");

    let delete_result = delete_nodes(&[node.id], &result.tree).expect("delete call should work");
    println!(
        "Deleted: {}, failed: {}",
        delete_result.deleted_count,
        delete_result.failed.len()
    );
}
