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

#[test]
fn exact_square_roots_include_both_edges() {
    for (stock, decision) in [
        (480000, Rebalance::Within),
        (520000, Rebalance::Within),
        (479999, Rebalance::ToTarget),
        (520001, Rebalance::ToTarget),
    ] {
        let mut i = flat(stock);
        i.plan.assets.truncate(2);
        i.plan.products.truncate(1);
        i.data.positions.truncate(1);
        i.data.cash = 1000000 - stock;
        i.plan.assets[0].base_bp = 5500;
        i.plan.assets[1].base_bp = 4500;
        i.plan.assets[1].sensitivity = Sensitivity::Half;
        let q = i.data.positions[0].quote.as_mut().unwrap();
        q.nav = 8100;
        q.peak.as_mut().unwrap().nav = 12100;
        let r = check(&i, decision);
        assert_eq!(r.rows[1].target, 500000);
    }
}

#[test]
fn proportional_irrational_roots_cancel_at_edge() {
    let mut i = flat(520000);
    i.data.cash = 0;
    i.data.positions[1].value = 480000;
    i.plan.assets[0].base_bp = 0;
    for (n, base, nav, peak) in [(1, 4500, 81, 242), (2, 5500, 1, 2)] {
        i.plan.assets[n].base_bp = base;
        i.plan.assets[n].sensitivity = Sensitivity::Half;
        let q = i.data.positions[n - 1].quote.as_mut().unwrap();
        q.nav = nav;
        q.peak.as_mut().unwrap().nav = peak;
    }
    check(&i, Rebalance::Within);
}

#[test]
fn reject_wrong_types_in_snapshot() {
    use serde_json::json;
    for path in [
        "/report/rebalance",
        "/report/rows/0/tolerance/reason",
        "/report/rows/0/tolerance/width_bp",
        "/input/plan/assets/0/tolerance_bp",
        "/report/rows/0/tolerance",
    ] {
        let mut i = flat(490000);
        if !path.ends_with("reason") && !path.ends_with("rebalance") {
            i.plan.assets[0].tolerance_bp = None;
        }
        let snapshot = Snapshot {
            version: 7,
            revision: 1,
            previous: String::new(),
            as_of: today().to_string(),
            saved_at: 0,
            report: Some(i.calculate(today()).unwrap()),
            input: i,
        };
        let mut data = json!(snapshot);
        let (parent, field) = path.rsplit_once('/').unwrap();
        let field_value = &mut data.pointer_mut(parent).unwrap()[field];
        *field_value = if field == "reason" || field == "rebalance" {
            json!({"within":null})
        } else {
            json!(null)
        };
        assert!(serde_json::from_value::<Snapshot>(data).is_err(), "{path}");
    }
}

// Alternating binomial coefficients cancel the first five orders of
// 1 / (D+n), leaving a genuine difference smaller than 10^-80.
#[test]
fn near_boundary_does_not_depend_on_asset_order() {
    for sign in [-1i64, 0, 1] {
        let mut i = flat(340000);
        i.data.cash = 480000;
        i.plan.assets[0].base_bp = 6000;
        let products = std::mem::take(&mut i.plan.products);
        let positions = std::mem::take(&mut i.data.positions);
        for (n, base, unit, peak) in [(0, 3000, 10625, 16), (1, 1000, 5625, 36)] {
            i.plan.assets[n + 1].base_bp = base;
            i.plan.assets[n + 1].sensitivity = Sensitivity::Half;
            for (k, c) in [1, 5, 10, 10, 5, 1].into_iter().enumerate() {
                let mut product = products[n].clone();
                product.name.push_str(&k.to_string());
                let mut pos = positions[n].clone();
                pos.product = product.name.clone();
                pos.value = c * unit;
                let q = pos.quote.as_mut().unwrap();
                let d = 100_000_000_000_000 + k as u64;
                q.nav = (9 * d)
                    .checked_add_signed(if k % 2 == 0 { sign } else { -sign })
                    .unwrap();
                q.peak.as_mut().unwrap().nav = peak * d;
                i.plan.products.push(product);
                i.data.positions.push(pos);
            }
        }
        let decision = if sign <= 0 {
            Rebalance::Within
        } else {
            Rebalance::ToTarget
        };
        check(&i, decision);
        i.plan.assets.swap(1, 2);
        check(&i, decision);
    }
}

#[test]
fn simulation_uses_shocked_targets_for_tolerance_and_cash() {
    let mut i = flat(500000);
    i.plan.assets[1].sensitivity = Sensitivity::Half;
    let q = i.data.positions[0].quote.as_mut().unwrap();
    q.peak.as_mut().unwrap().nav = q.nav;
    for a in &mut i.plan.assets {
        a.tolerance_bp = Some(1000);
    }
    let before = i.clone();
    let simulate = |bp| {
        i.simulate(
            today(),
            &[Shock {
                asset: i.plan.assets[1].name.clone(),
                drop_bp: bp,
            }],
        )
        .unwrap()
    };
    let small = simulate(100);
    let large = simulate(3600);
    assert_eq!(small.current.report, Some(i.calculate(today()).unwrap()));
    let r = small.simulated.report.unwrap();
    assert_eq!(r.rebalance, Some(Rebalance::Within));
    assert_ne!(r.rows[1].tolerance.as_ref().unwrap().gap_yen, 0);
    let f = small.simulated.funding.unwrap();
    assert_eq!((f.buy, f.sell, f.required_cash), (0, 0, 0));
    let r = large.simulated.report.unwrap();
    assert_eq!(r.rebalance, Some(Rebalance::ToTarget));
    // 0.50 / sqrt(0.64) normalized by 1.125 gives 5/9.
    // The other two assets have larger fractional remainders.
    assert_eq!(r.rows[1].target, 455555);
    assert_eq!(r.rows[1].tolerance.as_ref().unwrap().reason, Reason::Below);
    assert_eq!(
        r.rows[0].tolerance.as_ref().unwrap().reason,
        Reason::Funding
    );
    let f = large.simulated.funding.unwrap();
    assert_eq!(f.buy, r.rows[1].trade as u64);
    assert_eq!(f.required_cash, (-r.rows[0].trade) as u64);
    assert_eq!(f.buy - f.sell, f.required_cash);
    assert_eq!(i, before);
}

#[test]
fn a_sub_decimal_remainder_decides_cash_and_simulated_funding() {
    // Cash is just below a half yen. The first risky asset is just above
    // a half yen, so the last yen must go to it in either registration order.
    for simulate_drop in [false, true] {
        let mut i = flat(304640);
        i.data.cash = 522113;
        i.plan.assets[0].base_bp = 5610;
        i.plan.assets[0].tolerance_bp = None;
        let products = std::mem::take(&mut i.plan.products);
        let positions = std::mem::take(&mut i.data.positions);
        for (n, base, unit) in [(0, 2790, 2380), (1, 1600, 1699)] {
            i.plan.assets[n + 1].base_bp = base;
            i.plan.assets[n + 1].sensitivity = Sensitivity::Half;
            for (k, c) in [1, 7, 21, 35, 35, 21, 7, 1].into_iter().enumerate() {
                let mut product = products[n].clone();
                product.name.push_str(&k.to_string());
                let mut pos = positions[n].clone();
                pos.product = product.name.clone();
                pos.value = c * unit;
                let q = pos.quote.as_mut().unwrap();
                let d = 16_000_000_000 + k as u64;
                q.nav = (81 * d)
                    .checked_add_signed(if k % 2 == 0 { -121 } else { 121 })
                    .unwrap();
                let peak = &mut q.peak.as_mut().unwrap().nav;
                *peak = 121 * d;
                if n == 1 {
                    q.nav *= 64;
                    *peak *= 81;
                    if simulate_drop {
                        pos.value = (pos.value * 4).div_ceil(3);
                        q.nav *= 4;
                        *peak *= 3;
                    }
                }
                i.plan.products.push(product);
                i.data.positions.push(pos);
            }
        }
        let shock = Shock {
            asset: i.plan.assets[2].name.clone(),
            drop_bp: if simulate_drop { 2500 } else { 0 },
        };
        for _ in 0..2 {
            let s = i.simulate(today(), std::slice::from_ref(&shock)).unwrap();
            let r = s.simulated.report.unwrap();
            assert_eq!(r.rebalance, Some(Rebalance::ToTarget));
            assert_eq!(r.rows[0].target, 522112);
            assert_eq!(r.rows[0].trade, -1);
            let f = s.simulated.funding.unwrap();
            assert_eq!((f.buy, f.sell, f.required_cash), (12723, 12722, 1));
            i.plan.assets.swap(1, 2);
        }
    }
}
