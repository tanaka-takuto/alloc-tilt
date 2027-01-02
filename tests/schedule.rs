use alloc_tilt::*;
include!("support/fixtures.rs");

fn point(plan: &Plan, total_yen: u64, bases: &[u64]) -> AllocationPoint {
    AllocationPoint {
        total_yen,
        allocations: plan
            .assets
            .iter()
            .zip(bases)
            .map(|(a, &base_bp)| Allocation {
                asset: a.name.clone(),
                base_bp,
            })
            .collect(),
    }
}
fn scheduled() -> Input {
    let mut i = weighted_sample();
    for p in &mut i.data.positions {
        let q = p.quote.as_mut().unwrap();
        q.peak.as_mut().unwrap().nav = q.nav;
    }
    i.plan.schedule = Some(Schedule {
        first_yen: 1_000_000,
        points: vec![
            point(&i.plan, 2_000_000, &[4000, 6000, 0]),
            point(&i.plan, 3_000_000, &[1000, 5000, 4000]),
        ],
    });
    i
}
#[test]
fn smooth_in_both_directions() {
    let mut i = scheduled();
    for (total, bases) in [
        (999999, [2000, 5000, 3000]),
        (1000000, [2000, 5000, 3000]),
        (1000001, [2000, 5000, 3000]),
        (1250000, [2313, 5156, 2531]),
        (1999999, [4000, 6000, 0]),
        (2000000, [4000, 6000, 0]),
        (2000001, [4000, 6000, 0]),
        (2500000, [2500, 5500, 2000]),
        (2999999, [1000, 5000, 4000]),
        (3000000, [1000, 5000, 4000]),
        (3000001, [1000, 5000, 4000]),
        (100000000, [1000, 5000, 4000]),
        (1250000, [2313, 5156, 2531]),
        (900000, [2000, 5000, 3000]),
    ] {
        i.data.cash = total - 800000;
        let r = i.calculate(today()).unwrap();
        assert_eq!(r.rows.iter().map(|r| r.base_bp).collect::<Vec<_>>(), bases);
        assert_eq!(r.rows.iter().map(|r| r.target).sum::<u64>(), total);
        assert_eq!(r.rows.iter().map(|r| r.target_bp).sum::<u64>(), FULL);
        if total == 1250000 {
            assert_eq!(r.rows[0].target, 289063);
        }
    }
}
#[test]
fn example_and_extremes() {
    let mut i = scheduled();
    let mut gold = i.plan.assets[2].clone();
    gold.name = "金".into();
    i.plan.assets.push(gold);
    for (a, bp) in i.plan.assets.iter_mut().zip([1000, 9000, 0, 0]) {
        a.base_bp = bp;
    }
    i.plan.schedule = Some(Schedule {
        first_yen: 10000000,
        points: vec![
            point(&i.plan, 50000000, &[3000, 7000, 0, 0]),
            point(&i.plan, 100000000, &[1000, 6000, 1500, 1500]),
        ],
    });
    assert_eq!(i.plan.base_bps(30000000), [2000, 8000, 0, 0]);
    assert_eq!(i.plan.base_bps(75000000), [2000, 6500, 750, 750]);
    assert_eq!(i.plan.base_bps(MAX), [1000, 6000, 1500, 1500]);
    assert_eq!(i.calculate(today()).unwrap().rows[3].target, 0);
    i.data.cash = 50000001 - 800000;
    assert!(
        i.calculate(today())
            .unwrap_err()
            .to_string()
            .contains("金 は保有なし")
    );
    let mut i = scheduled();
    i.plan.schedule = Some(Schedule {
        first_yen: 0,
        points: vec![point(&i.plan, MAX, &[4000, 6000, 0])],
    });
    for v in [MAX / 4, MAX - 1, MAX] {
        i.data.cash = v - 800000;
        let r = i.calculate(today()).unwrap();
        assert_eq!(r.rows.iter().map(|r| r.target).sum::<u64>(), v);
        if v == MAX / 4 {
            assert_eq!(r.rows[0].target, 520312500000000);
        }
    }
}
#[test]
fn applies_drawdown_and_bounds_after_mixing() {
    let mut i = scheduled();
    i.data.cash = 700000;
    let q = i.data.positions[0].quote.as_mut().unwrap();
    q.nav /= 2;
    i.plan.assets[1].sensitivity = Sensitivity::Two;
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows[1].target, 1245283);
    let curve = Curve::new(&i, 1).unwrap();
    assert!((curve.target(curve.drop).unwrap() - 2.2 / 2.65).abs() < 1e-12);
    i.plan.assets[1].cap_bp = 6100;
    i.plan.assets[0].minimum_yen = 500000;
    let r = i.calculate(today()).unwrap();
    assert_eq!(
        r.rows.iter().map(|r| r.target).collect::<Vec<_>>(),
        [500000, 915000, 85000]
    );
    i.plan.assets[0].minimum_yen = 1500001;
    assert!(
        i.calculate(today())
            .unwrap_err()
            .to_string()
            .contains("1円不足")
    );
}
#[test]
fn invalid_first_and_impossible_yen_have_no_curve() {
    let mut i = scheduled();
    for a in &mut i.plan.assets {
        a.base_bp = 0;
    }
    assert!(i.plan.validate_schedule().is_err());
    assert!(Curve::new(&i, 1).is_none());
    i.plan.schedule.as_mut().unwrap().points.clear();
    for (a, bp) in i.plan.assets.iter_mut().zip([5000, 5000, 0]) {
        a.base_bp = bp;
        a.cap_bp = bp;
    }
    i.data.cash = 0;
    i.data.positions[0].value = 1;
    i.data.positions[1].value = 0;
    assert!(i.unavailable(today()).unwrap().contains("1円分不足"));
    assert!(i.evaluate(today()).unwrap().is_none());
    assert!(Curve::new(&i, 1).is_none());
}
#[test]
fn validates_every_anchor_even_without_holdings() {
    let mut i = scheduled();
    i.data = Data::absent();
    i.plan.products.clear();
    assert_eq!(i.evaluate(today()).unwrap(), None);
    for n in 0..6 {
        let mut x = i.clone();
        let s = x.plan.schedule.as_mut().unwrap();
        match n {
            0 => s.points[0].total_yen = s.first_yen,
            1 => s.points.reverse(),
            2 => s.points[1].allocations[0].base_bp += 1,
            3 => s.points[1].allocations.swap(0, 1),
            4 => s.points[1].total_yen = MAX + 1,
            _ => x.plan.assets[1].cap_bp = 5500,
        }
        assert!(x.evaluate(today()).is_err());
    }
    i.plan.schedule.as_mut().unwrap().points.clear();
    assert_eq!(i.evaluate(today()).unwrap(), None);
    assert_eq!(i.plan.base_bps(MAX), [2000, 5000, 3000]);
}
