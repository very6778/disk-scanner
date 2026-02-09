use disk_scanner::install_panic_log_hook;

#[test]
fn panic_hook_writes_to_log_file() {
    let temp = tempfile::tempdir().expect("tempdir");
    let log_file = temp.path().join("panic.log");
    install_panic_log_hook(&log_file).expect("install hook");

    let _ = std::thread::spawn(|| {
        panic!("panic visibility test");
    })
    .join();

    let content = std::fs::read_to_string(log_file).expect("read panic log");
    assert!(content.contains("panic"));
}
