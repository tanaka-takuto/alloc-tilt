use alloc_tilt::*;
include!("support/fixtures.rs");

fn mixed() -> Input {
    let mut i = weighted_sample();
    i.plan.assets.truncate(2);
    i.plan.assets[1].base_bp = 8000;
    i.plan.products[1].asset = i.plan.assets[1].name.clone();
    for (pos, (value, nav)) in i
        .data
        .positions
        .iter_mut()
        .zip([(700000, 9000), (300000, 7000)])
    {
        pos.value = value;
        let h = pos.quote.as_mut().unwrap();
        h.nav = nav;
        h.peak.as_mut().unwrap().nav = 10000;
    }
    i
}

#[test]
fn one_asset_two_products() {
    let mut i = mixed();
    assert_eq!(i.plan.version(), 4);
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[1].drop_bp, 1600);
    assert_eq!(r.rows[1].value, 1000000);
    assert_eq!(r.total, 1200000);
    // 0.8 / (0.8 + 0.2 * 0.84)
    assert_eq!(r.rows[1].target, 991736);
    assert_eq!(r.rows[1].trade, -8264);
    assert_eq!(r.rows[0].trade, 8264);
    assert_eq!(r.rows[0].drop_bp, 0);
    let c = Curve::new(&i, 1).unwrap();
    assert!((c.drop - 0.16).abs() < 1e-12);
    for power in Sensitivity::VALUES {
        i.plan.assets[1].sensitivity = power;
        let r = i.calculate(today()).unwrap();
        let expected = 1_200_000. * 0.8 / (0.8 + 0.2 * 0.84f64.powf(f64::from(power)));
        assert_eq!(r.rows[1].target, expected.round() as u64);
        assert_eq!(r.rows.iter().map(|row| row.target).sum::<u64>(), r.total);
        assert_eq!(r.rows.iter().map(|row| row.trade).sum::<i64>(), 0);
    }
    i.plan.assets[1].cap_bp = 8100;
    assert_eq!(i.calculate(today()).unwrap().rows[1].target, 972000);
}

#[test]
fn isolate_prices_from_value_changes() {
    let old = mixed();
    let mut new = old.clone();
    let name = &old.plan.assets[1].name;
    new.data.positions[1].value = 700000;
    assert_eq!(
        new.change(&old, name),
        Some(Change {
            price_pt_1e5: 0,
            composition_pt_1e5: 400000
        })
    );
    new.data.positions[1].value = 300000;
    new.data.positions[0].quote.as_mut().unwrap().nav = 8000;
    let price = new.change(&old, name).unwrap();
    assert!(price.price_pt_1e5 > 0);
    assert_eq!(price.composition_pt_1e5, 0);
    new.plan.products[0].name.push('別');
    assert_eq!(new.change(&old, name), None);
}

#[test]
fn no_invented_prices_or_zero_weight_trades() {
    for n in 0..7 {
        let mut i = mixed();
        match n {
            0 => i.data.positions[0].quote.as_mut().unwrap().peak = None,
            1 => {
                i.data.positions[0]
                    .quote
                    .as_mut()
                    .unwrap()
                    .peak
                    .as_mut()
                    .unwrap()
                    .nav = 5000
            }
            2 => i.data.positions[0].quote.as_mut().unwrap().nav = 0,
            3 => i.data.positions.iter_mut().for_each(|h| h.value = 0),
            4 => {
                i.data.positions.clear();
                i.plan.products.clear();
                i.data.cash = 0;
            }
            5 => i.data.markets = sample().data.markets,
            _ => {
                i.data.positions[0]
                    .quote
                    .as_mut()
                    .unwrap()
                    .peak
                    .as_mut()
                    .unwrap()
                    .date = today().to_string()
            }
        }
        assert!(i.calculate(today()).is_err(), "{n}");
    }
    let mut i = mixed();
    i.data.positions[0].value = 0;
    assert_eq!(i.calculate(today()).unwrap().rows[1].drop_bp, 3000);
    i.data = Data::absent();
    i.plan.products.clear();
    assert_eq!(i.evaluate(today()).unwrap(), None);
    assert!(i.calculate(today()).is_err());
    let value = serde_json::to_value(&i).unwrap();
    assert!(value.get("data").is_none());
    assert_eq!(serde_json::from_value::<Input>(value).unwrap(), i);
    i.plan.assets[1].base_bp -= 1;
    assert!(i.evaluate(today()).is_err());
}

#[test]
fn balances_without_prices_and_legacy_rounding() {
    let mut i = mixed();
    i.data.positions[0].quote = None;
    assert_eq!(i.evaluate(today()).unwrap(), None);
    assert_eq!(i.balances()[1].1, 1000000);
    assert_eq!(i.total(), Some(1200000));
    for key in ["quantity", "unit"] {
        assert!(!serde_json::to_string(&i).unwrap().contains(key));
    }
    let mut old = sample();
    old.data.holdings[0].quantity = 1;
    old.data.holdings[0].nav = 5000;
    let report = old.calculate(today()).unwrap();
    let new = old.current();
    assert_eq!(new.total(), Some(report.total));
    assert_eq!(new.data.positions[0].value, 1);
    assert!(new.data.positions[0].quote.as_ref().unwrap().peak.is_none());
    assert_eq!(new.evaluate(today()).unwrap(), None);
    let mut stale = mixed();
    stale.data.positions[0].quote.as_mut().unwrap().date =
        (today() - time::Duration::days(8)).to_string();
    assert_eq!(stale.evaluate(today()).unwrap(), None);
    assert_eq!(stale.total(), Some(1200000));
}
