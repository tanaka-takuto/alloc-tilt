use alloc_tilt::*;
include!("support/fixtures.rs");

fn flat(stock: u64) -> Input {
    let mut i = weighted_sample();
    for a in &mut i.plan.assets {
        if a.name != CASH {
            a.sensitivity = Sensitivity::Zero;
        }
        a.tolerance_bp = Some(200);
    }
    i.data.positions[0].value = stock;
    i.data.cash = 700000 - stock;
    i
}

fn check(i: &Input, decision: Rebalance) -> Report {
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rebalance, Some(decision));
    assert_eq!(r.rows.iter().map(|r| r.trade).sum::<i64>(), 0);
    for row in &r.rows {
        let gap = row.target as i64 - row.value as i64;
        assert_eq!(row.tolerance.as_ref().unwrap().gap_yen, gap);
        assert_eq!(
            row.trade,
            if decision == Rebalance::ToTarget {
                gap
            } else {
                0
            }
        );
    }
    r
}

#[test]
fn inclusive_edges_and_one_yen_outside() {
    for v in [480000, 520000] {
        check(&flat(v), Rebalance::Within);
    }
    for (value, reason) in [(479999, Reason::Below), (520001, Reason::Above)] {
        let mut i = flat(value);
        i.plan.assets[0].tolerance_bp = Some(300);
        let r = check(&i, Rebalance::ToTarget);
        assert_eq!(r.rows[1].tolerance.as_ref().unwrap().reason, reason);
        assert_eq!(
            r.rows[0].tolerance.as_ref().unwrap().reason,
            Reason::Funding
        );
    }
}

#[test]
fn constraints_and_missing_data_win() {
    let mut i = flat(490000);
    i.plan.assets[1].minimum_yen = 495000;
    i.plan.assets[0].cap_bp = 2000;
    let r = check(&i, Rebalance::ToTarget);
    assert_eq!(r.rows[0].tolerance.as_ref().unwrap().reason, Reason::Cap);
    assert_eq!(
        r.rows[1].tolerance.as_ref().unwrap().reason,
        Reason::Minimum
    );
    i.plan.assets[0].minimum_yen = 200001;
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(i.unavailable(today()).unwrap().contains("上限"));
    let mut i = flat(490000);
    i.data.positions[0].quote = None;
    assert!(i.evaluate(today()).unwrap().is_none());
    i.plan.assets[0].tolerance_bp = Some(FULL + 1);
    assert!(i.evaluate(today()).is_err());
}

#[test]
fn mixed_settings_and_sub_yen_drift() {
    let mut i = flat(490000);
    i.plan.assets[0].tolerance_bp = None;
    let r = check(&i, Rebalance::ToTarget);
    assert_eq!(r.rows[0].tolerance.as_ref().unwrap().reason, Reason::Unset);
    let mut i = flat(500000);
    i.plan.assets[0].tolerance_bp = Some(0);
    i.data.positions[0].value += 1;
    check(&i, Rebalance::Rounded);
    i.plan.assets.iter_mut().for_each(|a| a.cap_bp = a.base_bp);
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(i.unavailable(today()).unwrap().contains("円単位"));
}

#[test]
fn uses_dynamic_target_and_preserves_legacy_trades() {
    let mut i = weighted_sample();
    let original = i.calculate(today()).unwrap();
    assert_eq!(original.rebalance, None);
    for a in &mut i.plan.assets {
        a.tolerance_bp = Some(100);
    }
    let r = check(&i, Rebalance::ToTarget);
    for (a, b) in original.rows.iter().zip(r.rows) {
        assert_eq!((a.target, a.trade), (b.target, b.trade));
    }
}
