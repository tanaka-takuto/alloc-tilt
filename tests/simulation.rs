use alloc_tilt::*;
include!("support/fixtures.rs");
fn shock(asset: &str, drop_bp: u64) -> Shock {
    Shock {
        asset: asset.into(),
        drop_bp,
    }
}

#[test]
fn exact_price_and_multiple_products() {
    let mut i = weighted_sample();
    let mut product = i.plan.products[0].clone();
    product.name = "二本目".into();
    let mut pos = i.data.positions[0].clone();
    pos.product = product.name.clone();
    pos.value = 500000;
    let q = pos.quote.as_mut().unwrap();
    q.nav = 1;
    q.peak.as_mut().unwrap().nav = 1;
    q.peak.as_mut().unwrap().date = q.date.clone();
    i.plan.products.push(product);
    i.data.positions.push(pos);
    let q = i.data.positions[0].quote.as_mut().unwrap();
    q.nav = 8;
    q.peak.as_mut().unwrap().nav = 10;
    i.data.positions.reverse();
    let original = i.clone();
    let zero = i.simulate(today(), &[shock("海の株式", 0)]).unwrap();
    assert_eq!(zero.current, zero.simulated);
    assert_eq!(zero.current.report, Some(i.calculate(today()).unwrap()));
    let s = i
        .simulate(today(), &[shock("海の株式", 5000), shock("森の債券", 2500)])
        .unwrap();
    assert_eq!(s.loss_yen, 575000);
    let r = s.simulated.report.unwrap();
    assert_eq!(r.total, 925000);
    assert_eq!(r.rows[0].value, 200000);
    assert_eq!(r.rows[1].value, 500000);
    assert_eq!(r.rows[1].drop_bp, 5500);
    assert_eq!(r.rows[2].value, 225000);
    assert_eq!(i, original);
}
#[test]
fn constraints_and_interpolation() {
    let mut i = weighted_sample();
    i.plan.schedule = Some(Schedule {
        first_yen: 500000,
        points: vec![AllocationPoint {
            total_yen: 1000000,
            allocations: i
                .plan
                .assets
                .iter()
                .zip([3000, 5000, 2000])
                .map(|(a, base_bp)| Allocation {
                    asset: a.name.clone(),
                    base_bp,
                })
                .collect(),
        }],
    });
    i.plan.assets[1].cap_bp = 5500;
    i.plan.assets[0].minimum_yen = 180000;
    let s = i.simulate(today(), &[shock("海の株式", 5000)]).unwrap();
    let r = s.simulated.report.unwrap();
    assert_eq!(r.rows[0].base_bp, 2500);
    assert!(r.rows[0].target >= 180000);
    assert_eq!(r.rows[1].target, 412500);
    i.plan.assets[1].minimum_yen = 450000;
    let s = i.simulate(today(), &[shock("海の株式", 5000)]).unwrap();
    assert!(s.current.report.is_some());
    assert!(s.simulated.report.is_none() && s.simulated.funding.is_none());
    assert!(s.simulated.reason.unwrap().contains("37500"));
}
#[test]
fn invalid_and_missing() {
    let mut i = weighted_sample();
    for v in [
        vec![shock(CASH, 0)],
        vec![shock("金", 1)],
        vec![shock("海の株式", FULL)],
        vec![shock("海の株式", 1); 2],
    ] {
        assert!(i.simulate(today(), &v).is_err());
    }
    let s = i.simulate(today(), &[shock("海の株式", 9999)]).unwrap();
    assert_eq!(s.simulated.report.unwrap().rows[1].value, 50);
    i.data.positions[0].quote = None;
    let s = i.simulate(today(), &[shock("海の株式", 1)]).unwrap();
    assert!(s.simulated.reason.unwrap().contains("現在値"));
    assert!(s.simulated.funding.is_none());
}
#[test]
fn stdin_never_opens_store() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let home = tempfile::tempdir().unwrap();
    for bp in [1000, 10000] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_alloc-tilt"))
            .arg("simulate")
            .env("HOME", home.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = Scenario {
            input: weighted_sample(),
            shocks: vec![shock("海の株式", bp)],
        };
        c.stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(&input).unwrap())
            .unwrap();
        let output = c.wait_with_output().unwrap();
        assert_eq!(output.status.success(), bp < FULL);
        if bp < FULL {
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["loss_yen"],
                50000
            );
        }
        assert_eq!(home.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
fn cash_before_and_after_sale_and_unpriced_dust() {
    let mut i = weighted_sample();
    let s = i.simulate(today(), &[shock("海の株式", 3500)]).unwrap();
    let f = s.simulated.funding.unwrap();
    assert_eq!(f.buy, 215492);
    assert_eq!(f.sell, 125099);
    assert_eq!(f.required_cash, 90393);
    assert_eq!(f.shortfall_before_sales, 15492);
    assert_eq!(f.shortfall_after_sales, 0);
    let mut p = i.plan.products[0].clone();
    p.name = "少額".into();
    i.data.positions.push(Position {
        product: p.name.clone(),
        value: 1,
        quote: None,
    });
    i.plan.products.push(p);
    let s = i.simulate(today(), &[shock("海の株式", 1)]).unwrap();
    assert!(s.simulated.report.is_none());
    assert!(s.simulated.reason.unwrap().contains("少額"));
}

#[test]
fn zero_value_has_no_drawdown_even_with_a_minimum_purchase() {
    let mut i = weighted_sample();
    i.plan.products.truncate(1);
    i.plan.assets.truncate(2);
    i.data.positions.truncate(1);
    i.data.cash = 1000000;
    i.data.positions[0].value = 9999;
    let q = i.data.positions[0].quote.as_mut().unwrap();
    q.nav = 8;
    q.peak.as_mut().unwrap().nav = 10;
    i.plan.assets[0].base_bp = FULL;
    i.plan.assets[1].base_bp = 0;
    i.plan.assets[1].minimum_yen = 250000;
    i.plan.schedule = Some(Schedule {
        first_yen: 1000000,
        points: vec![AllocationPoint {
            total_yen: 1009999,
            allocations: i
                .plan
                .assets
                .iter()
                .map(|a| Allocation {
                    asset: a.name.clone(),
                    base_bp: 5000,
                })
                .collect(),
        }],
    });
    let s = i.simulate(today(), &[shock("海の株式", 9999)]).unwrap();
    assert_eq!(s.current.drawdown_bp, [None, Some(2000)]);
    assert_eq!(s.simulated.drawdown_bp, [None, None]);
    assert_eq!(s.simulated.report.unwrap().rows[1].trade, 250000);
}

#[test]
fn zero_shocks_keep_the_same_yen_rounding_and_totals() {
    let mut cap = weighted_sample();
    cap.plan.products.truncate(1);
    cap.data.positions.truncate(1);
    cap.plan.assets.truncate(2);
    cap.data.cash = 400000;
    cap.data.positions[0].value = 600001;
    cap.plan.assets[0].base_bp = 4000;
    cap.plan.assets[1].base_bp = 6000;
    cap.plan.assets[1].cap_bp = 6000;
    let mut tie = weighted_sample();
    tie.data.cash = 0;
    tie.plan.assets[0].base_bp = 0;
    tie.plan.assets[1].base_bp = 3000;
    tie.plan.assets[2].base_bp = 7000;
    tie.plan.assets[1].sensitivity = Sensitivity::Half;
    for (p, (value, nav, peak)) in tie.data.positions.iter_mut().zip([(1, 9, 49), (2, 1, 1)]) {
        p.value = value;
        let q = p.quote.as_mut().unwrap();
        q.nav = nav;
        q.peak.as_mut().unwrap().nav = peak;
    }
    for limit in [FULL, 9000] {
        tie.plan.assets[1].cap_bp = limit;
        let mut band = tie.clone();
        band.plan.assets[0].tolerance_bp = Some(0);
        // 30% × sqrt(49/9) = 70%. Give the tied yen to the first asset.
        assert_eq!(band.calculate(today()).unwrap().rows[1].target, 2);
        assert_eq!(tie.calculate(today()).unwrap().rows[1].target, 2);
    }
    for i in [cap, tie] {
        let expected = i.calculate(today()).unwrap();
        let s = i.simulate(today(), &[shock("海の株式", 0)]).unwrap();
        assert_eq!(s.loss_yen, 0);
        assert_eq!(s.current, s.simulated);
        assert_eq!(s.simulated.report.as_ref(), Some(&expected));
        assert_eq!(
            expected.rows.iter().map(|r| r.target).sum::<u64>(),
            expected.total
        );
        assert_eq!(expected.rows.iter().map(|r| r.trade).sum::<i64>(), 0);
    }
}
