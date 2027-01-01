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
    let data = &update["data"];
    let holding = &data["holdings"][0];
    let market = &data["markets"][0];
    for (path, array) in [
        ("", json!([true, update["checksum"], 1, data])),
        (
            "/data",
            json!([
                data["date"],
                data["source"],
                data["cash"],
                data["markets"],
                data["holdings"]
            ]),
        ),
        (
            "/data/holdings/0",
            json!([
                holding["product"],
                holding["nav"],
                holding["quantity"],
                holding["date"],
                holding["source"]
            ]),
        ),
        (
            "/data/markets/0",
            json!([
                market["asset"],
                market["price"],
                market["date"],
                market["source"],
                market["ath"],
                market["ath_date"],
                market["ath_source"]
            ]),
        ),
    ] {
        let mut positional = update.clone();
        *positional.pointer_mut(path).unwrap() = array;
        run("--demo validate", &positional, false);
        run("--demo import", &positional, false);
    }
    assert_eq!(run("--demo template", &none, true), update);
    let mut invalid = update.clone();
    invalid["data"]["date"] = json!("2027-02-29");
    let error = run("--demo validate", &invalid, false);
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .ends_with("YYYY-MM-DD で入力してください")
    );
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

#[test]
fn cannot_redirect_or_expose_inputs() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join("Library/Application Support/Alloc Tilt");
    std::fs::create_dir_all(base.join("portfolio")).unwrap();
    std::os::unix::fs::symlink(base.join("portfolio"), base.join("demo")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .args(["--demo", "init"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        std::fs::read_dir(base.join("portfolio")).unwrap().count(),
        0
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("calculate")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"private-value":1}"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(!String::from_utf8_lossy(&out.stderr).contains("private-value"));
}
#[test]
fn concurrent_writes() {
    let home = tempfile::tempdir().unwrap();
    let run = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"));
        cmd.env("HOME", home.path())
            .arg("--demo")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    };
    assert!(run().arg("init").output().unwrap().status.success());
    let update = run().arg("template").output().unwrap().stdout;
    let writers: Vec<_> = (0..4)
        .map(|_| {
            let mut child = run().arg("import").stdin(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(&update).unwrap();
            child
        })
        .collect();
    assert_eq!(
        writers
            .into_iter()
            .map(|c| c.wait_with_output().unwrap())
            .filter(|o| o.status.success())
            .count(),
        1
    );
    let records: Value =
        serde_json::from_slice(&run().arg("history").output().unwrap().stdout).unwrap();
    assert_eq!(records.as_array().unwrap().len(), 2);
    assert_eq!(
        std::fs::read_dir(
            home.path()
                .join("Library/Application Support/Alloc Tilt/demo")
        )
        .unwrap()
        .count(),
        2
    );
}

#[test]
fn closed_output_reports_committed_update() {
    let home = tempfile::tempdir().unwrap();
    let mut cli = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"));
    cli.env("HOME", home.path()).arg("--demo");
    let output = cli.arg("init").output().unwrap();
    let entry: Value = serde_json::from_slice(&output.stdout).unwrap();
    let update = json!({"demo":true,"revision":1,"checksum":entry["checksum"],"data":entry["snapshot"]["input"]["data"]});
    let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .args(["--demo", "import"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(update.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["saved"],
        true
    );
    assert!(
        home.path()
            .join("Library/Application Support/Alloc Tilt/demo/000000000002.json")
            .is_file()
    );
}

#[test]
fn validate_and_import_check_head_after_stdin() {
    let home = tempfile::tempdir().unwrap();
    let run = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"));
        cmd.env("HOME", home.path())
            .arg("--demo")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    };
    assert!(run().arg("init").output().unwrap().status.success());
    for cmd in ["validate", "import"] {
        let data = run().arg("template").output().unwrap().stdout;
        let mut pending = run().arg(cmd).stdin(Stdio::piped()).spawn().unwrap();
        let mut stdin = pending.stdin.take().unwrap();
        stdin.write_all(&data[..data.len() - 2]).unwrap();
        let mut newer = run().arg("import").stdin(Stdio::piped()).spawn().unwrap();
        newer.stdin.take().unwrap().write_all(&data).unwrap();
        assert!(newer.wait_with_output().unwrap().status.success());
        stdin.write_all(&data[data.len() - 2..]).unwrap();
        drop(stdin);
        let out = pending.wait_with_output().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("古い版"));
    }
}

#[test]
fn non_utf8_args_return_json() {
    use std::os::unix::ffi::OsStrExt;
    let out = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .arg(std::ffi::OsStr::from_bytes(&[0xff]))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"].is_string());
}
