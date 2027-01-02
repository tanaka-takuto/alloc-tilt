use alloc_tilt::*;
include!("support/fixtures.rs");

fn flat() -> Input {
    let mut i = weighted_sample();
    for p in &mut i.data.positions {
        let q = p.quote.as_mut().unwrap();
        q.peak.as_mut().unwrap().nav = q.nav;
        p.value *= 10;
    }
    i.data.cash *= 10;
    i
}
fn targets(i: &Input) -> Vec<u64> {
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows.iter().map(|row| row.target).sum::<u64>(), r.total);
    assert_eq!(r.rows.iter().map(|row| row.trade).sum::<i64>(), 0);
    assert_eq!(r.rows.iter().map(|row| row.target_bp).sum::<u64>(), FULL);
    for (n, (row, a)) in r.rows.iter().zip(&i.plan.assets).enumerate() {
        assert!(row.target >= a.minimum_yen);
        assert!(row.target as u128 * FULL as u128 <= r.total as u128 * a.cap_bp as u128);
        if n > 0 {
            let c = Curve::new(i, n).unwrap();
            assert!(
                (c.target(c.drop).unwrap() * 1e7 - row.target_pct_1e5.unwrap() as f64).abs() < 1.01
            );
        }
    }
    r.rows.iter().map(|row| row.target).collect()
}
#[test]
fn cash_floor_and_nonbinding_minimum() {
    let mut i = flat();
    let before = i.calculate(today()).unwrap();
    let old = serde_json::to_string(&i).unwrap();
    assert!(!old.contains("minimum_yen"));
    let mut explicit = serde_json::to_value(&i).unwrap();
    explicit["plan"]["assets"][0]["minimum_yen"] = 0.into();
    assert_eq!(
        serde_json::to_string(&serde_json::from_value::<Input>(explicit).unwrap()).unwrap(),
        old
    );
    i.plan.assets[0].minimum_yen = 2_000_000;
    assert_eq!(i.calculate(today()).unwrap(), before);
    i.plan.assets[0].minimum_yen = 3_000_000;
    assert_eq!(targets(&i), [3_000_000, 4_375_000, 2_625_000]);
    assert_eq!(
        i.calculate(today()).unwrap().rows[0].shortfall_yen,
        1_000_000
    );
}
#[test]
fn simultaneous_bounds_and_zero_weight() {
    let mut i = flat();
    i.data.positions[0].quote.as_mut().unwrap().nav = 100;
    i.plan.assets[1].cap_bp = 5500;
    i.plan.assets[0].minimum_yen = 2_500_000;
    i.plan.assets[2].minimum_yen = 1_000_000;
    assert_eq!(targets(&i), [2_500_000, 5_500_000, 2_000_000]);
    i.plan.assets[2].minimum_yen = 3_000_000;
    assert_eq!(targets(&i), [2_500_000, 4_500_000, 3_000_000]);
    assert_eq!(
        i.calculate(today()).unwrap().rows[1].cap_applied,
        Some(false)
    );
    i.plan.assets[0].base_bp = 0;
    i.plan.assets[2].base_bp = 5000;
    assert_eq!(targets(&i), [2_500_000, 4_500_000, 3_000_000]);
    i.plan.assets[2].minimum_yen = 7_500_000;
    assert_eq!(targets(&i), [2_500_000, 0, 7_500_000]);
}
#[test]
fn infeasible_constraints_never_trade() {
    let mut i = flat();
    i.plan.assets[0].minimum_yen = 10_000_001;
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(i.unavailable(today()).unwrap().contains("1円不足"));
    i.plan.assets[0].minimum_yen = 3_000_000;
    i.plan.assets[0].cap_bp = 2500;
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(i.unavailable(today()).unwrap().contains("500000円不足"));
    let stale = i.unavailable(today() + time::Duration::days(8)).unwrap();
    assert!(stale.contains("500000円不足") && stale.contains("確認日"));
    assert!(Curve::new(&i, 1).is_none());
}
#[test]
fn cap_alone_must_hold_after_yen_rounding() {
    let mut i = flat();
    i.data.cash = 1;
    for p in &mut i.data.positions {
        p.value = 3;
    }
    i.plan.assets[1].cap_bp = 5000;
    assert_eq!(targets(&i), [2, 3, 2]);
    let simulated = i.simulate(today(), &[]).unwrap();
    assert_eq!(simulated.simulated.report.unwrap().rows[1].target, 3);
    i.plan.assets[0].cap_bp = 2000;
    i.plan.assets[2].cap_bp = 3000;
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(i.unavailable(today()).unwrap().contains("1円分不足"));
}

#[test]
fn whole_yen_capacity_and_largest_remainder() {
    let mut i = flat();
    i.data.cash = 1;
    for p in &mut i.data.positions {
        p.value = 3
    }
    i.plan.assets[0].minimum_yen = 1;
    i.plan.assets[1].cap_bp = 5000;
    assert_eq!(targets(&i), [2, 3, 2]);
    assert_eq!(
        i.calculate(today()).unwrap().rows[1].yen_adjustment,
        Some(-1)
    );
    i.plan.assets[0].cap_bp = 2000;
    i.plan.assets[2].cap_bp = 3000;
    assert!(i.evaluate(today()).unwrap().is_none());
    let reason = i.unavailable(today()).unwrap();
    assert!(reason.contains("1円分不足"));
    assert!(!reason.contains("0%"));
}
#[test]
fn max_total_and_one_yen_left() {
    let mut i = flat();
    i.data.cash = MAX - 8_000_000;
    i.plan.assets[0].minimum_yen = MAX - 1;
    assert_eq!(targets(&i), [MAX - 1, 1, 0]);
}
