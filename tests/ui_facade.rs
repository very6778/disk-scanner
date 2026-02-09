use disk_scanner::{
    build_ui_snapshot, delete_by_stable_ids, list_children, scan, EntryTypeDto, ScanOptions,
    UiListOptions, UiOrder, UiSortKey,
};

#[test]
fn list_children_supports_sort_and_filters() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(root.join("dir-a")).expect("create dir");
    std::fs::write(root.join("z.txt"), b"12345").expect("write z");
    std::fs::write(root.join("a.txt"), b"1").expect("write a");

    let roots = vec![root.as_path()];
    let result = scan(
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

    let snapshot = build_ui_snapshot(&result);
    let root_id = snapshot.root_ids()[0];

    let by_name = list_children(
        &snapshot,
        root_id,
        &UiListOptions {
            sort: UiSortKey::Name,
            order: UiOrder::Asc,
            ..UiListOptions::default()
        },
    );

    assert_eq!(by_name[0].name, "a.txt");
    assert_eq!(by_name[1].name, "dir-a");
    assert_eq!(by_name[2].name, "z.txt");

    let files_only = list_children(
        &snapshot,
        root_id,
        &UiListOptions {
            include_dirs: false,
            ..UiListOptions::default()
        },
    );
    assert!(files_only
        .iter()
        .all(|n| matches!(n.entry_type, EntryTypeDto::File)));
}

#[test]
fn stable_id_survives_rescan_for_same_path() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");
    std::fs::write(root.join("keep.txt"), b"data").expect("write");

    let roots = vec![root.as_path()];
    let first = scan(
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

    let second = scan(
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

    let snap_a = build_ui_snapshot(&first);
    let snap_b = build_ui_snapshot(&second);

    let root_a = snap_a.root_ids()[0];
    let root_b = snap_b.root_ids()[0];

    let id_a = list_children(&snap_a, root_a, &UiListOptions::default())
        .into_iter()
        .find(|n| n.name == "keep.txt")
        .expect("keep in first")
        .id;

    let id_b = list_children(&snap_b, root_b, &UiListOptions::default())
        .into_iter()
        .find(|n| n.name == "keep.txt")
        .expect("keep in second")
        .id;

    assert_eq!(id_a, id_b);
}

#[cfg(feature = "trash-support")]
#[test]
fn delete_by_stable_id_updates_snapshot_tree_and_stats() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");
    std::fs::write(root.join("a.txt"), b"1").expect("write a");
    std::fs::write(root.join("b.txt"), b"2").expect("write b");

    let roots = vec![root.as_path()];
    let result = scan(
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

    let mut snapshot = build_ui_snapshot(&result);
    let root_id = snapshot.root_ids()[0];
    let target = list_children(&snapshot, root_id, &UiListOptions::default())
        .into_iter()
        .find(|n| n.name == "a.txt")
        .expect("a.txt node")
        .id;

    let before = snapshot.stats().total_size;
    let summary = delete_by_stable_ids(&[target], &mut snapshot).expect("delete");

    assert!(summary.failed.is_empty());
    assert!(summary.deleted >= 1);
    assert!(snapshot.stats().total_size < before);

    let children_after = list_children(&snapshot, root_id, &UiListOptions::default());
    assert!(!children_after.iter().any(|n| n.name == "a.txt"));
}
