use alloc_tilt::*;
include!("support/fixtures.rs");

fn flat(cash: u64, stock: u64, bond: u64) -> Input {
    let mut i = weighted_sample();
    i.data.cash = cash;
    for (p, v) in i.data.positions.iter_mut().zip([stock, bond]) {
        p.value = v;
        let q = p.quote.as_mut().unwrap();
        q.peak.as_mut().unwrap().nav = q.nav;
    }
    i
}

#[test]
fn funded_reasons_include_every_trigger_and_respect_boundaries() {
    let mut i = flat(10000, 40000, 30000);
    for a in &mut i.plan.assets {
        a.tolerance_bp = Some(2000);
    }
    let check = |i: &Input, expected: [Reason; 3], buys| {
        let c = i.contribution(today(), 20000).unwrap();
        assert_eq!(c.purchases_yen, buys);
        assert_eq!(
            c.rows
                .iter()
                .map(|r| r.reason_at_deposit)
                .collect::<Vec<_>>(),
            expected
        );
        let mut funded = i.clone();
        funded.data.cash += 20000;
        let report = funded.calculate(today()).unwrap();
        for (r, ordinary) in c.rows.iter().zip(report.rows) {
            if let Some(t) = ordinary.tolerance {
                assert_eq!(r.reason_at_deposit, t.reason);
            }
        }
    };
    use Reason::*;
    i.plan.assets[0].cap_bp = 3000;
    i.plan.assets[1].minimum_yen = 40000;
    check(&i, [Within, Within, Within], 0);
    i.plan.assets[0].cap_bp = 2500;
    check(&i, [Cap, Funding, Within], 10000);
    i.plan.assets[1].minimum_yen = 40001;
    check(&i, [Cap, Minimum, Within], 10000);
    i.plan.assets[0].cap_bp = 3000;
    check(&i, [Funding, Minimum, Within], 10000);
    i.plan.assets[0].cap_bp = 2500;
    for a in &mut i.plan.assets {
        a.tolerance_bp = None;
    }
    check(&i, [Cap, Minimum, OnTarget], 10000);
    i.plan.assets[1].minimum_yen = 0;
    i.plan.assets[1].tolerance_bp = Some(999);
    check(&i, [Cap, Below, OnTarget], 10000);
    i.plan.assets[0].cap_bp = FULL;
    i.plan.assets[0].tolerance_bp = Some(999);
    i.plan.assets[1].tolerance_bp = None;
    check(&i, [Above, Unset, OnTarget], 10000);
}

#[test]
fn near_limit_uses_remaining_room_on_the_first_attempt() {
    let i = flat(MAX - 7, 1, 1);
    let input = serde_json::to_string(&i).unwrap();
    for amount in ["9000000000000001", "18446744073709551616", "6"] {
        let request = format!(r#"{{"deposit_yen":{amount},"input":{input}}}"#);
        let parsed: ContributionRequest = serde_json::from_str(&request).unwrap();
        assert!(
            parsed
                .calculate(today())
                .unwrap_err()
                .to_string()
                .contains("1〜5円")
        );
    }
    assert!(i.contribution_from_digits(today(), "5").is_ok());
    for amount in [
        "1e0",
        "1.0",
        r#""1""#,
        "-1",
        "null",
        "true",
        "[]",
        r#"1,"deposit_yen":2"#,
    ] {
        let request = format!(r#"{{"input":{input},"deposit_yen":{amount}}}"#);
        assert!(serde_json::from_str::<ContributionRequest>(&request).is_err());
    }
    assert!(serde_json::from_str::<ContributionRequest>(&format!("[{input},1]")).is_err());
}

#[test]
fn cli_reports_input_range_even_beyond_u64() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let home = tempfile::tempdir().unwrap();
    let run = |amount: u128| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .env("HOME", home.path())
            .arg("contribute")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = serde_json::to_string(&flat(10, 40, 30)).unwrap();
        write!(
            child.stdin.take().unwrap(),
            r#"{{"input":{input},"deposit_yen":{amount}}}"#
        )
        .unwrap();
        child.wait_with_output().unwrap()
    };
    let max = u128::from(MAX);
    for amount in [1, max - 80] {
        assert!(run(amount).status.success());
    }
    for amount in [
        0,
        max - 79,
        max,
        max + 1,
        u128::from(u64::MAX),
        u128::from(u64::MAX) + 1,
        u128::MAX,
    ] {
        let o = run(amount);
        assert!(!o.status.success());
        assert!(o.stdout.is_empty());
        let value: serde_json::Value = serde_json::from_slice(&o.stderr).unwrap();
        let ceiling = max - 80;
        assert!(
            value["error"]
                .as_str()
                .unwrap()
                .contains(&format!("1〜{ceiling}円")),
            "{value}"
        );
    }
    assert!(
        !home
            .path()
            .join("Library/Application Support/Alloc Tilt")
            .exists()
    );
}

#[test]
fn distinguishes_unset_and_rounded_at_deposit() {
    let mut i = flat(150001, 500002, 300001);
    for expected in [None, Some(Rebalance::Rounded)] {
        let c = i.contribution(today(), 50000).unwrap();
        assert_eq!(c.rebalance_at_deposit, expected);
        assert_eq!(c.purchases_yen, 0);
        assert!(c.rows.iter().all(|r| r.gap_yen == 0));
        for a in &mut i.plan.assets {
            a.tolerance_bp = Some(0);
        }
    }
}

#[test]
fn half_power_tie_follows_registration_order_without_tolerance() {
    let mut i = flat(0, 4, 4);
    for (a, base) in i.plan.assets.iter_mut().zip([0, 4500, 5500]) {
        a.base_bp = base;
    }
    i.plan.assets[1].sensitivity = Sensitivity::Half;
    let q = i.data.positions[0].quote.as_mut().unwrap();
    q.nav = 81;
    q.peak.as_mut().unwrap().nav = 121;
    let c = i.contribution(today(), 1).unwrap();
    i.data.cash = 1;
    let normal = i.calculate(today()).unwrap();
    // 45% × sqrt(121/81) = 55%. Both targets are 4.5 yen.
    assert_eq!(c.rows[1].added_yen, 1);
    assert_eq!(c.rows[2].added_yen, 0);
    for (row, expected) in c.rows.iter().zip(normal.rows) {
        assert_eq!(row.target_yen, expected.target);
    }
}

#[test]
fn locked_balances_do_not_count_towards_missing_minimums() {
    let mut i = flat(80, 5, 5);
    i.plan.assets[1].minimum_yen = 60;
    i.plan.assets[2].minimum_yen = 50;
    assert!(
        i.contribution(today(), 10)
            .unwrap_err()
            .to_string()
            .contains("90円不足")
    );
}

#[test]
fn fractional_caps_cannot_be_rounded_up() {
    let mut i = flat(0, 1, 1);
    i.plan.assets[1].cap_bp = 5000;
    let c = i.contribution(today(), 1).unwrap();
    assert_eq!(c.rows[1].target_yen, 1);
    assert_eq!(c.rows[1].added_yen, 0);
    for a in &mut i.plan.assets {
        a.cap_bp = a.base_bp;
    }
    assert!(
        i.contribution(today(), 1)
            .unwrap_err()
            .to_string()
            .contains("配分先")
    );
}

#[test]
fn minimum_then_proportional_deficits_without_selling() {
    let mut i = flat(40, 30, 10);
    i.plan.assets[2].minimum_yen = 20;
    let before = i.clone();
    let c = i.contribution(today(), 20).unwrap();
    assert_eq!(i, before);
    assert_eq!(c.purchases_yen, 20);
    assert_eq!(
        c.rows.iter().map(|a| a.added_yen).collect::<Vec<_>>(),
        [0, 7, 13]
    );
    assert_eq!(c.rows[0].gap_yen, -20);
    assert_eq!(c.rows[1].gap_yen, 13);
    assert!(
        i.contribution(today(), 9)
            .unwrap_err()
            .to_string()
            .contains("1円不足")
    );
}

#[test]
fn caps_and_odd_yen() {
    let mut i = flat(20, 5, 4);
    i.plan.assets[0].cap_bp = 6500;
    assert!(
        i.contribution(today(), 1)
            .unwrap_err()
            .to_string()
            .contains("上限を1円")
    );
    for amount in 2..200 {
        let c = i.contribution(today(), amount).unwrap();
        assert_eq!(c.purchases_yen + c.retained_yen, amount);
        assert_eq!(
            c.rows.iter().map(|r| r.projected_yen).sum::<u64>(),
            29 + amount
        );
        for (r, a) in c.rows.iter().zip(&i.plan.assets) {
            assert!(r.projected_yen >= r.current_yen);
            assert!(r.projected_yen * FULL <= a.cap_bp * c.total_yen);
        }
    }
}

#[test]
fn deposit_is_cash_when_within_inclusive_bands() {
    let mut i = flat(20, 48, 30);
    for a in &mut i.plan.assets {
        a.tolerance_bp = Some(200);
    }
    let c = i.contribution(today(), 2).unwrap();
    assert!(c.within_at_deposit);
    assert_eq!(c.retained_yen, 2);
    i.plan.assets[1].tolerance_bp = Some(199);
    assert_eq!(i.contribution(today(), 2).unwrap().purchases_yen, 2);
}

#[test]
fn uses_post_deposit_schedule_and_rejects_invalid_amounts() {
    let mut i = flat(10, 40, 30);
    i.plan.schedule = Some(Schedule {
        first_yen: 80,
        points: vec![AllocationPoint {
            total_yen: 100,
            allocations: i
                .plan
                .assets
                .iter()
                .zip([1000, 6000, 3000])
                .map(|(a, base_bp)| Allocation {
                    asset: a.name.clone(),
                    base_bp,
                })
                .collect(),
        }],
    });
    assert_eq!(i.contribution(today(), 20).unwrap().rows[1].target_yen, 60);
    for v in [0, MAX, u64::MAX] {
        assert!(i.contribution(today(), v).is_err());
    }
    i.data.positions[0].quote = None;
    assert!(i.contribution(today(), 20).is_err());
}

#[test]
fn stdin_only_does_not_initialize_history() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("contribute")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            &serde_json::to_vec(&serde_json::json!({"input":flat(10,40,30),"deposit_yen":20}))
                .unwrap(),
        )
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["retained_yen"], 10);
    assert_eq!(value["purchases_yen"], 10);
    let mut interrupted = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
        .env("HOME", home.path())
        .arg("contribute")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(interrupted.stdout.take());
    serde_json::to_writer(
        interrupted.stdin.take().unwrap(),
        &serde_json::json!({"input":flat(10,40,30),"deposit_yen":20}),
    )
    .unwrap();
    let failure = interrupted.wait_with_output().unwrap();
    assert!(!failure.status.success());
    let error: serde_json::Value = serde_json::from_slice(&failure.stderr).unwrap();
    assert_eq!(error["saved"], false);
    assert!(!error["error"].as_str().unwrap().contains("history"));
    assert!(
        !home
            .path()
            .join("Library/Application Support/Alloc Tilt")
            .exists()
    );
}
