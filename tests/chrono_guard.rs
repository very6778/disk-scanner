use std::process::Command;

#[test]
fn trash_dependency_tree_excludes_chrono() {
    let output = Command::new("cargo")
        .args(["tree", "-e", "features"])
        .output()
        .expect("cargo tree should run");

    assert!(output.status.success(), "cargo tree failed");
    let stdout = String::from_utf8(output.stdout).expect("utf8 output");
    assert!(stdout.contains("trash v"), "trash dependency must exist");
    assert!(
        !stdout.contains("chrono"),
        "chrono should not appear in dependency tree when using trash-support"
    );
}
