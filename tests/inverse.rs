use alloc_tilt::*;
include!("support/fixtures.rs");

fn half() -> Input {
    let mut i = sample();
    i.plan.assets[0].base_bp = 0;
    i.plan.assets[2].base_bp = 5000;
    i.data.markets[0].price = 9000;
    i.data.markets[1].price = 10000;
    i
}
fn verify(i: &Input) -> Report {
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows.iter().map(|v| v.trade).sum::<i64>(), 0);
    assert_eq!(r.rows.iter().map(|v| v.target).sum::<u64>(), r.total);
    assert_eq!(r.rows.iter().map(|v| v.target_bp).sum::<u64>(), FULL);
    assert_eq!(
        r.rows
            .iter()
            .map(|v| v.target_pct_1e5.unwrap())
            .sum::<u64>(),
        10_000_000
    );
    for (a, v) in i.plan.assets.iter().zip(&r.rows) {
        assert!(v.target_bp <= a.cap_bp && v.target_pct_1e5.unwrap() <= a.cap_bp * 1000);
    }
    r
}
#[test]
fn inverse_uses_unrounded_weights_for_yen() {
    let mut i = half();
    let r = verify(&i);
    assert_eq!(r.rows[1].target_pct_1e5, Some(5263158));
    assert_eq!(r.rows[2].target_pct_1e5, Some(4736842));
    assert_eq!(r.rows[1].trade, 26316);
    i.data.markets[0].price = 5000;
    let r = verify(&i);
    assert_eq!(r.rows[1].target_bp, 6667);
    assert_eq!(r.rows[1].target, 666667);
    i.plan.assets[1].cap_bp = 6000;
    let r = verify(&i);
    assert_eq!(r.rows[1].target, 600000);
    assert_eq!(r.rows[2].target, 400000);
    assert_eq!(r.rows[1].cap_applied, Some(true));
    let c = Curve::new(&i, 1).unwrap();
    assert!(c.target(1.).is_none());
    let knee = 1. / 3.;
    assert!((c.target(knee - 1e-9).unwrap() - 0.6).abs() < 1e-9);
    assert_eq!(c.target(knee + 1e-9), Some(0.6));
}
#[test]
fn clamp_in_multiple_rounds_and_preserve_zero() {
    let mut i = sample();
    i.data.markets[0].price = 100;
    i.data.markets[1].price = 2500;
    i.plan.assets[1].cap_bp = 5500;
    i.plan.assets[2].cap_bp = 3400;
    let r = verify(&i);
    assert_eq!(
        r.rows.iter().map(|v| v.target_bp).collect::<Vec<_>>(),
        [1100, 5500, 3400]
    );
    for (n, row) in r.rows.iter().enumerate().skip(1) {
        assert_eq!(row.cap_applied, Some(true));
        let c = Curve::new(&i, n).unwrap();
        assert!((c.target(c.drop).unwrap() * 10000. - row.target_bp as f64).abs() < 1e-9);
    }
    let mut i = half();
    for m in &mut i.data.markets {
        m.price = 1;
        m.ath = MAX
    }
    i.data.cash = MAX - 800000;
    let r = verify(&i);
    assert_eq!(r.rows[0].target, 0);
    assert_eq!(r.rows[1].target, MAX / 2);
    i.data.markets[1].price = MAX;
    let r = verify(&i);
    assert_eq!(r.rows[2].target, 1);
    assert_eq!(r.rows[1].target, MAX - 1);
}
#[test]
fn inverse_rejects_invalid_ranges_and_mixed_rules() {
    for change in [
        (|i: &mut Input| i.data.markets[0].price = 0) as fn(&mut Input),
        |i| i.data.markets[0].ath = 0,
        |i| i.data.markets[0].ath = 8999,
        |i| i.plan.assets[1].cap_bp = 4999,
        |i| i.plan.assets[1].cap_bp = 10001,
        |i| {
            i.plan.assets[1].steps.push(Step {
                drop_bp: 1000,
                add_bp: 100,
            })
        },
        |i| i.plan.funding = CASH.into(),
    ] {
        let mut i = half();
        change(&mut i);
        assert!(i.calculate(today()).is_err());
    }
}
#[test]
fn curve_tracks_allocation_across_cap_changes() {
    let mut i = sample();
    for cap in [5000, 5100, 6200, 10000] {
        i.plan.assets[1].cap_bp = cap;
        i.plan.assets[2].cap_bp = 3600;
        i.data.markets[1].price = 3400;
        let c = Curve::new(&i, 1).unwrap();
        let mut prev = 0.;
        for price in (1..=10000).rev().step_by(37) {
            i.data.markets[0].price = price;
            let y = c.target(1. - price as f64 / 10000.).unwrap();
            assert!(y >= prev && y <= cap as f64 / 10000.);
            let r = verify(&i);
            assert!((y * 1e7 - r.rows[1].target_pct_1e5.unwrap() as f64).abs() < 1.);
            prev = y;
        }
    }
}
#[test]
fn sensitivity_examples_and_curve() {
    let mut i = half();
    i.data.markets[0].price = 5000;
    for (s, expected) in Sensitivity::VALUES
        .into_iter()
        .zip([500000, 585786, 666667, 738796, 800000])
    {
        i.plan.assets[1].sensitivity = s;
        let r = verify(&i);
        assert_eq!(r.rows[1].target, expected);
        let c = Curve::new(&i, 1).unwrap();
        assert!((c.target(c.drop).unwrap() * 1e6 - expected as f64).abs() < 0.51);
        assert_eq!(
            serde_json::from_str::<Input>(&serde_json::to_string(&i).unwrap()).unwrap(),
            i
        );
    }
    i.plan.assets[1].cap_bp = 6000;
    assert_eq!(verify(&i).rows[1].target, 600000);
    i.plan.assets[1].sensitivity = Sensitivity::Zero;
    i.data.markets[1].price = 5000;
    assert_eq!(verify(&i).rows[1].target, 333333);
}
#[test]
fn extreme_current_point_is_part_of_curve() {
    let mut i = half();
    for m in &mut i.data.markets {
        m.ath = 6_000_000_000_000_000;
        m.price = 1
    }
    for s in Sensitivity::VALUES {
        i.plan.assets[1].sensitivity = s;
        i.plan.assets[2].sensitivity = s;
        let r = verify(&i);
        assert_eq!(r.rows[1].target, 500000);
        let c = Curve::new(&i, 1).unwrap();
        assert!((c.target(c.drop).unwrap() - 0.5).abs() < 1e-12);
        assert!(
            c.points()
                .iter()
                .any(|&(x, y)| x == c.drop && (y - 0.5).abs() < 1e-12)
        );
    }
}
#[test]
fn proportional_square_roots_preserve_yen_ties() {
    let mut i = half();
    i.data.cash = 1;
    i.data.holdings.iter_mut().for_each(|h| h.quantity = 0);
    i.plan.assets[1].base_bp = 2500;
    i.plan.assets[2].base_bp = 7500;
    for a in i.plan.assets.iter_mut().skip(1) {
        a.sensitivity = Sensitivity::Half
    }
    i.data.markets[0].ath = 18;
    i.data.markets[1].ath = 2;
    for m in &mut i.data.markets {
        m.price = 1
    }
    assert_eq!(verify(&i).rows[1].target, 1);
}
#[test]
fn strict_strategy_and_sensitivity() {
    let mut raw = serde_json::to_value(sample()).unwrap();
    raw["plan"]["strategy"] = serde_json::json!({"inverse":null});
    assert!(serde_json::from_value::<Input>(raw).is_err());
    for v in [
        "1e-500",
        "2.00000000000000001",
        "-1",
        "2.5",
        "0.1",
        "null",
        "true",
        "{}",
        "[]",
        "\"0.5\"",
    ] {
        assert!(serde_json::from_str::<Sensitivity>(v).is_err());
    }
}

#[test]
fn exact_multiplier_labels() {
    assert_eq!(
        Sensitivity::Two.display_multiplier(MAX, 1),
        format!("{}.00000", (MAX as u128).pow(2))
    );
    assert_eq!(
        Sensitivity::One.display_multiplier(MAX, 7),
        "1285714285714285.71429"
    );
    assert_eq!(Sensitivity::Half.display_multiplier(2, 1), "1.41421");
    assert_eq!(Sensitivity::OneHalf.display_multiplier(2, 1), "2.82843");
    assert_eq!(Sensitivity::Zero.display_multiplier(MAX, 1), "1.00000");
}
