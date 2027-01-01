use alloc_tilt::*;
use sha2::{Digest, Sha256};
include!("support/fixtures.rs");

fn seed(home: &tempfile::TempDir) -> serde_json::Value {
    let input = sample();
    let snapshot = Snapshot {
        version: input.plan.version(),
        revision: 1,
        previous: String::new(),
        as_of: today().to_string(),
        saved_at: 0,
        report: input.calculate(today()).unwrap(),
        input,
    };
    let checksum = format!(
        "{:02x?}",
        Sha256::digest(serde_json::to_vec(&snapshot).unwrap()).as_slice()
    );
    let entry = Entry { snapshot, checksum };
    let folder = home
        .path()
        .join("Library/Application Support/Alloc Tilt/portfolio");
    std::fs::create_dir_all(&folder).unwrap();
    let file = std::fs::File::create_new(folder.join("000000000001.json")).unwrap();
    serde_json::to_writer(file, &entry).unwrap();
    json!(entry)
}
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
    assert_eq!(run("history", &none, true), json!([]));
    let first = seed(&home);
    let sample = first["snapshot"]["input"].clone();
    let r = run("calculate", &sample, true);
    assert_eq!(first["snapshot"]["report"], r);
    let mut update = run("template", &none, true);
    let mut foreign = update.clone();
    foreign["demo"] = json!(true);
    run("import", &foreign, false);
    let data = &update["data"];
    let holding = &data["holdings"][0];
    let market = &data["markets"][0];
    for (path, array) in [
        ("", json!([false, update["checksum"], 1, data])),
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
        run("validate", &positional, false);
        run("import", &positional, false);
    }
    assert_eq!(run("template", &none, true), update);
    let mut invalid = sample.clone();
    invalid["data"]["date"] = json!("2027-02-29");
    let error = run("calculate", &invalid, false);
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .ends_with("YYYY-MM-DD で入力してください")
    );
    update["plan"] = sample["plan"].clone();
    run("import", &update, false);
    update.as_object_mut().unwrap().remove("plan");
    update["data"]["markets"][0]["ath"] = json!(9000);
    run("validate", &update, false);
    update["data"]["markets"][0]["ath"] = json!(10000);
    update["data"]["cash"] = json!(10);
    let preview = run("validate", &update, true);
    let second = run("import", &update, true);
    assert_eq!(second["snapshot"]["report"], preview);
    run("import", &update, false);
    assert_eq!(run("show", &none, true)["entry"], second);
    assert_eq!(run("replay 1", &none, true), first);
    let path = home
        .path()
        .join("Library/Application Support/Alloc Tilt/portfolio/000000000001.json");
    let mut broken = first;
    broken["snapshot"]["input"]["data"]["source"] = json!("changed");
    std::fs::write(&path, broken.to_string()).unwrap();
    run("show", &none, false);
    run("template", &none, false);
    assert_eq!(std::fs::read_to_string(path).unwrap(), broken.to_string());
}

#[test]
fn cannot_redirect_or_expose_inputs() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join("Library/Application Support/Alloc Tilt");
    std::fs::create_dir_all(base.join("target")).unwrap();
    std::os::unix::fs::symlink(base.join("target"), base.join("portfolio")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("history")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(std::fs::read_dir(base.join("target")).unwrap().count(), 0);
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
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    };
    seed(&home);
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
                .join("Library/Application Support/Alloc Tilt/portfolio")
        )
        .unwrap()
        .count(),
        2
    );
}

#[test]
fn closed_output_reports_committed_update() {
    let home = tempfile::tempdir().unwrap();
    let entry = seed(&home);
    let update = json!({"demo":false,"revision":1,"checksum":entry["checksum"],"data":entry["snapshot"]["input"]["data"]});
    let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("import")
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
            .join("Library/Application Support/Alloc Tilt/portfolio/000000000002.json")
            .is_file()
    );
}

#[test]
fn validate_and_import_check_head_after_stdin() {
    let home = tempfile::tempdir().unwrap();
    let run = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"));
        cmd.env("HOME", home.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    };
    seed(&home);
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

#[test]
fn obsolete_commands_do_not_access_portfolio() {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().join("Library/Application Support/Alloc Tilt");
    let old = base.join("demo");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("000000000001.json"), "keep").unwrap();
    for op in ["--demo", "--demo init", "init", "sample", "--smoke-test"] {
        let result = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .args(op.split_whitespace())
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!base.join("portfolio").exists());
    }
    let output = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("history")
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"[]\n");
    assert_eq!(
        std::fs::read(old.join("000000000001.json")).unwrap(),
        b"keep"
    );
}
