#[cfg(windows)]
mod windows_only {
    use disk_scanner::{scan, ScanOptions};

    #[test]
    fn directory_size_is_not_zero_on_windows_when_inode_enabled() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&root).expect("create dir");

        let roots = vec![root.as_path()];
        let result = scan(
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

        assert!(result.stats.total_size > 0);
    }
}
