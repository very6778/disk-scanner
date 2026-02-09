use disk_scanner::{compare_usage, get_volume_info, scan, ScanOptions};

#[test]
fn usage_breakdown_reports_unaccounted_delta() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    std::fs::create_dir_all(&root).expect("create dir");
    std::fs::write(root.join("a.bin"), [1_u8; 16]).expect("write");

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

    let volume = get_volume_info(&root).expect("volume info");
    let breakdown = compare_usage(&result, &volume);

    assert_eq!(breakdown.scanned_bytes, 16);
    assert_eq!(breakdown.os_used_bytes, volume.used_bytes);
    assert!(breakdown.accounted_bytes <= breakdown.os_used_bytes);
    assert_eq!(
        breakdown.os_used_bytes,
        breakdown.accounted_bytes + breakdown.system_and_restricted_bytes
    );
}
