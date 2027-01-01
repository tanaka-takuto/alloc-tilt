use std::process::Command;

#[test]
fn private_files_are_ignored() {
    for path in [
        "portfolio.json",
        "nested/Assets.JsOn.bak",
        "data/input.csv",
        "private/export",
        ".env.local",
    ] {
        let status = Command::new("git")
            .args(["check-ignore", "--no-index", "-q", path])
            .status()
            .unwrap();
        assert!(status.success(), "Git must ignore {path}");
    }
}
