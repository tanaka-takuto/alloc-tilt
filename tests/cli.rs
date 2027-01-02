use alloc_tilt::*;
use sha2::{Digest, Sha256};
include!("support/fixtures.rs");

fn seed(home: &tempfile::TempDir) -> serde_json::Value {
    let input = weighted_sample();
    let snapshot = Snapshot {
        version: input.plan.version(),
        revision: 1,
        previous: String::new(),
        as_of: today().to_string(),
        saved_at: 0,
        report: Some(input.calculate(today()).unwrap()),
        input,
    };
    write_snapshot(home, snapshot)
}

fn write_snapshot(home: &tempfile::TempDir, snapshot: Snapshot) -> serde_json::Value {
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
fn show_corrects_v4_rounding_without_rewriting_replay() {
    for feasible in [true, false] {
        let home = tempfile::tempdir().unwrap();
        let mut input = weighted_sample();
        input.data.cash = 1;
        for p in &mut input.data.positions {
            p.value = 3;
            let q = p.quote.as_mut().unwrap();
            q.peak.as_mut().unwrap().nav = q.nav;
        }
        // The unrounded weight equals the cap, so format 4 rounded as if uncapped.
        let report = input.calculate(today()).unwrap();
        assert_eq!(report.rows[1].target, 4);
        input.plan.assets[1].cap_bp = 5000;
        if !feasible {
            input.plan.assets[0].cap_bp = 2000;
            input.plan.assets[2].cap_bp = 3000;
        }
        let original = write_snapshot(
            &home,
            Snapshot {
                version: 4,
                revision: 1,
                previous: String::new(),
                as_of: today().to_string(),
                saved_at: 0,
                input,
                report: Some(report),
            },
        );
        let run = |args: &[&str]| {
            let out = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
                .env("HOME", home.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            serde_json::from_slice::<Value>(&out.stdout).unwrap()
        };
        let show = run(&["show"]);
        assert_eq!(show["stale"], false);
        if feasible {
            assert_eq!(show["report"]["rows"][1]["target"], 3);
            assert_eq!(show["rebalance"]["rows"][1]["yen"], 0);
            assert_eq!(show["entry"], original);
        } else {
            assert!(show["report"].is_null());
            assert!(show.get("entry").is_none());
            assert!(show["reason"].as_str().unwrap().contains("1円分不足"));
        }
        assert_eq!(run(&["replay", "1"]), original);
    }
}

#[test]
fn read_only_legacy_queries() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    seed(&home);
    let base = home.path().join("Library/Application Support/Alloc Tilt");
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o500)).unwrap();
    for args in ["history", "show", "replay 1", "template"] {
        let o = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
    }
    std::fs::set_permissions(&base, std::fs::Permissions::from_mode(0o700)).unwrap();
}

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
    let mut scheduled = json!(weighted_sample());
    scheduled["plan"]["schedule"] = json!({"first_yen":0,"points":[{"total_yen":2000000,"allocations":[{"asset":"現金","base_bp":4000},{"asset":"海の株式","base_bp":6000},{"asset":"森の債券","base_bp":0}]}]});
    let calculated = run("calculate", &scheduled, true);
    assert_eq!(calculated["base_bp"], json!([3000, 5500, 1500]));
    assert_eq!(calculated["rows"][0]["base_bp"], 3000);
    let first = seed(&home);
    let sample = first["snapshot"]["input"].clone();
    let r = run("calculate", &sample, true);
    assert_eq!(first["snapshot"]["report"], r);
    let mut tolerated = sample.clone();
    for a in tolerated["plan"]["assets"].as_array_mut().unwrap() {
        a["tolerance_bp"] = json!(700);
    }
    let inside = run("calculate", &tolerated, true);
    assert_eq!(inside["rebalance"], "within");
    assert_eq!(inside["rows"][1]["trade"], 0);
    assert_eq!(
        inside["rows"][1]["tolerance"]["gap_yen"],
        r["rows"][1]["trade"]
    );
    tolerated["plan"]["assets"][1]["tolerance_bp"] = json!(200);
    let outside = run("calculate", &tolerated, true);
    assert_eq!(outside["rebalance"], "to_target");
    assert_eq!(outside["rows"][0]["tolerance"]["reason"], "funding");
    assert_eq!(outside["rows"][1]["tolerance"]["reason"], "below");
    for invalid in [json!(-1), json!(0.1), json!(10001), json!("2"), Value::Null] {
        tolerated["plan"]["assets"][1]["tolerance_bp"] = invalid;
        run("calculate", &tolerated, false);
    }
    let mut limited = sample.clone();
    limited["plan"]["assets"][0]["minimum_yen"] = json!(300000);
    let result = run("calculate", &limited, true);
    assert_eq!(result["rows"][0]["target"], 300000);
    assert_eq!(result["minimums"][0]["shortfall_yen"], 100000);
    limited["plan"]["assets"][0]["minimum_yen"] = json!(1000001);
    let result = run("calculate", &limited, true);
    assert!(result["report"].is_null() && result.get("rows").is_none());
    assert!(result["reason"].as_str().unwrap().contains("1円不足"));
    for invalid in [json!(-1), json!(1.2), json!(MAX + 1), Value::Null] {
        limited["plan"]["assets"][0]["minimum_yen"] = invalid;
        run("calculate", &limited, false);
    }
    let mut update = run("template", &none, true);
    let mut foreign = update.clone();
    foreign["demo"] = json!(true);
    run("import", &foreign, false);
    let data = &update["data"];
    let h = &data["positions"][0];
    for (path, array) in [
        ("", json!([false, update["checksum"], 1, data])),
        (
            "/data",
            json!([
                data["date"],
                data["source"],
                data["cash"],
                [],
                [],
                data["positions"]
            ]),
        ),
        (
            "/data/positions/0",
            json!([h["product"], h["value"], h["quote"]]),
        ),
        (
            "/data/positions/0/quote",
            json!([
                10000,
                h["quote"]["date"],
                h["quote"]["source"],
                h["quote"]["peak"]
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
    update["data"]["positions"][0]["quote"]["peak"]["nav"] = json!(9000);
    run("validate", &update, false);
    update["data"]["positions"][0]["quote"]["peak"]["nav"] = json!(12821);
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

#[test]
fn valuation_only_then_quotes_and_totals() {
    let home = tempfile::tempdir().unwrap();
    seed(&home);
    let run = |cmd: &str, input: Option<&Value>| {
        let mut proc = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .arg(cmd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(input) = input {
            proc.stdin
                .take()
                .unwrap()
                .write_all(input.to_string().as_bytes())
                .unwrap();
        }
        let result = proc.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    let mut update = run("template", None);
    for field in ["quantity", "unit"] {
        assert!(!update.to_string().contains(field))
    }
    let p = &mut update["data"]["positions"][0];
    p["value"] = json!(700000);
    let quote = p.as_object_mut().unwrap().remove("quote").unwrap();
    let preview = run("validate", Some(&update));
    assert_eq!(preview["total"], 1200000);
    assert!(preview["report"].is_null());
    run("import", Some(&update));
    let partial = run("show", None);
    assert_eq!(partial["total"], 1200000);
    assert!(partial.get("rebalance").is_none());
    let mut fresh = run("template", None);
    fresh["data"]["positions"][0]["quote"] = quote;
    let report = run("validate", Some(&fresh));
    run("import", Some(&fresh));
    let shown = run("show", None);
    assert_eq!(shown["report"], report);
    let reb = &shown["rebalance"];
    assert_eq!(
        reb["sell"].as_i64().unwrap() - reb["buy"].as_i64().unwrap(),
        report["rows"][0]["trade"].as_i64().unwrap()
    );
    assert_eq!(run("history", None)[1]["total"], 1200000);
}
