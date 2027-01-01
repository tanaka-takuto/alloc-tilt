use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn workflow() {
    let home = tempfile::tempdir().unwrap();
    let run = |cmd: &str, input: &Value, success: bool| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .args(cmd.split_whitespace())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_null() {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.to_string().as_bytes())
                .unwrap()
        }
        let o = child.wait_with_output().unwrap();
        assert_eq!(
            o.status.success(),
            success,
            "{cmd} {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice::<Value>(if success { &o.stdout } else { &o.stderr }).unwrap()
    };
    let none = Value::Null;
    let sample = run("sample", &none, true);
    let r = run("calculate", &sample, true);
    let first = run("--demo init", &none, true);
    assert_eq!(first["snapshot"]["report"], r);
    run("--demo init", &none, false);
    assert_eq!(run("history", &none, true), json!([]));
    let mut update = run("--demo template", &none, true);
    update["plan"] = sample["plan"].clone();
    run("--demo import", &update, false);
    update.as_object_mut().unwrap().remove("plan");
    update["data"]["markets"][0]["ath"] = json!(9000);
    run("--demo validate", &update, false);
    update["data"]["markets"][0]["ath"] = json!(10000);
    update["data"]["cash"] = json!(10);
    let preview = run("--demo validate", &update, true);
    let second = run("--demo import", &update, true);
    assert_eq!(second["snapshot"]["report"], preview);
    run("--demo import", &update, false);
    assert_eq!(run("--demo show", &none, true)["entry"], second);
    assert_eq!(run("--demo replay 1", &none, true), first);
    let path = home
        .path()
        .join("Library/Application Support/Alloc Tilt/demo/000000000001.json");
    let mut broken = first;
    broken["snapshot"]["input"]["data"]["source"] = json!("changed");
    std::fs::write(&path, broken.to_string()).unwrap();
    run("--demo show", &none, false);
    run("--demo init", &none, false);
    assert_eq!(std::fs::read_to_string(path).unwrap(), broken.to_string());
}
