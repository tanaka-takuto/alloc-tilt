use alloc_tilt::*;
include!("support/fixtures.rs");
#[test]
fn cap_and_threshold() {
    let mut i = legacy_sample();
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.total, 1000000);
    assert_eq!(r.rows[1].trade, 100000);
    assert_eq!(r.rows[2].trade, 0);
    for (price, extra) in [
        (9001, 0),
        (9000, 500),
        (8001, 500),
        (8000, 1000),
        (10000, 0),
    ] {
        i.data.markets[0].price = price;
        assert_eq!(i.calculate(today()).unwrap().rows[1].requested_bp, extra);
    }
}
#[test]
fn shortage_and_rounding() {
    let mut i = legacy_sample();
    i.data.markets[1].price = 8000;
    i.plan.assets[0].base_bp = 501;
    i.plan.assets[1].base_bp = 6499;
    i.plan.assets[1].cap_bp = 8000;
    i.data.cash = 1;
    i.data.holdings[0].quantity = 1;
    i.data.holdings[0].nav = 5000;
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows[1].value, 1);
    assert_eq!(r.funded_bp, 501);
    assert_eq!(r.rows[1].target_bp, 6499 + 273);
    assert_eq!(r.rows[2].target_bp, 3228);
    assert_eq!(r.rows[0].target_bp, 0);
    assert_eq!(r.rows.iter().map(|r| r.trade).sum::<i64>(), 0);
    assert_eq!(r.rows.iter().map(|r| r.current_bp).sum::<u64>(), FULL);
}
#[test]
fn reject_invalid_inputs() {
    for change in [
        (|i: &mut Input| i.data.markets[0].price = 10001) as fn(&mut Input),
        |i| i.data.markets[0].ath = 0,
        |i| i.plan.assets.swap(0, 1),
        |i| i.data.markets[0].ath_date = "2099-01-01".into(),
        |i| i.data.date = format!("+{}", today()),
        |i| i.data.holdings[0].date = format!("+{}", today()),
        |i| i.data.markets[0].date = format!("+{}", today()),
        |i| i.data.markets[0].ath_date = "-0001-01-01".into(),
        |i| i.data.markets[0].ath_date = "0000-01-01".into(),
        |i| i.data.holdings[0].date = (today() - time::Duration::days(8)).to_string(),
        |i| i.data.source.clear(),
        |i| i.plan.products[0].unit = Some(0),
        |i| i.plan.assets[1].steps.reverse(),
        |i| i.plan.assets[1].base_bp = 4000,
        |i| i.plan.funding = "未登録".into(),
        |i| i.data.holdings[1] = i.data.holdings[0].clone(),
        |i| {
            i.data.cash = 0;
            i.data.holdings.iter_mut().for_each(|h| h.quantity = 0)
        },
        |i| {
            i.data.holdings[0].quantity = MAX;
            i.data.holdings[0].nav = MAX
        },
    ] {
        let mut i = legacy_sample();
        change(&mut i);
        assert!(i.calculate(today()).is_err())
    }
}

#[test]
fn non_cash_funding_and_multiple_products() {
    let mut i = legacy_sample();
    i.plan.funding = "森の債券".into();
    i.plan.assets[2].steps.clear();
    let mut p = i.plan.products[0].clone();
    p.name = "追加分".into();
    p.unit = Some(1);
    let mut h = i.data.holdings[0].clone();
    h.product = p.name.clone();
    h.quantity = 10;
    h.nav = 10000;
    i.plan.products.push(p);
    i.data.holdings.push(h);
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.total, 1100000);
    assert_eq!(
        r.rows.iter().map(|v| v.trade).collect::<Vec<_>>(),
        [20000, 60000, -80000]
    );
    assert_eq!(
        r.rows.iter().map(|v| v.target_bp).collect::<Vec<_>>(),
        [2000, 6000, 2000]
    );
}

#[test]
fn quote_age_and_rounding_ties() {
    let mut i = legacy_sample();
    i.data.markets[0].date = (today() - time::Duration::days(7)).to_string();
    i.data.markets[0].price = 10000;
    i.data.cash = 1;
    i.data.holdings.iter_mut().for_each(|h| h.quantity = 0);
    i.plan.assets[0].base_bp = 5000;
    i.plan.assets[2].base_bp = 0;
    let r = i.calculate(today()).unwrap();
    assert_eq!(r.rows[0].target, 1);
    assert!(i.calculate(today() + time::Duration::days(1)).is_err());
    i.data.markets[0].date = (today() + time::Duration::days(1)).to_string();
    assert!(i.calculate(today()).is_err());
}
#[test]
fn ath_date_is_first_record() {
    let mut i = legacy_sample();
    let old = i.data.markets[0].ath_date.clone();
    i.data.markets[0].price = 11000;
    i.data.markets[0].ath = 11000;
    i.data.markets[0].ath_date = today().to_string();
    let prev = Entry {
        snapshot: Snapshot {
            version: 1,
            revision: 1,
            previous: String::new(),
            saved_at: 0,
            as_of: today().to_string(),
            report: Some(i.calculate(today()).unwrap()),
            input: i.clone(),
        },
        checksum: String::new(),
    };
    i.data.markets[0].ath_date = old;
    i.data.markets[0].price = 7800;
    assert!(i.check_update(Some(&prev)).is_err());
    i.data.markets[0].price = 12000;
    i.data.markets[0].ath = 12000;
    i.data.markets[0].ath_date = today().to_string();
    assert!(i.check_update(Some(&prev)).is_ok());
}

#[test]
fn reject_equivalent_display_names() {
    for (a, b) in [
        ("テストガ", "テストカ\u{3099}"),
        ("Ａ", "A"),
        ("テスト", "テス\u{200b}ト"),
    ] {
        let mut i = legacy_sample();
        for (n, name) in [a, b].iter().enumerate() {
            i.plan.assets[n + 1].name = name.to_string();
            i.data.markets[n].asset = name.to_string();
            i.plan.products[n].asset = name.to_string();
        }
        assert!(i.calculate(today()).is_err());
        let mut i = legacy_sample();
        for (n, name) in [a, b].iter().enumerate() {
            i.plan.products[n].name = name.to_string();
            i.data.holdings[n].product = name.to_string();
        }
        assert!(i.calculate(today()).is_err());
    }
}

#[test]
fn reject_invisible_source() {
    let mut i = legacy_sample();
    i.data.source = "\u{2060}".into();
    assert!(i.calculate(today()).is_err());
}

#[test]
fn invisible_unicode_is_not_a_source() {
    for c in ['\u{200e}', '\u{200f}', '\u{034f}', '\u{00ad}', '\u{fe0f}'] {
        let mut input = legacy_sample();
        input.data.markets[0].source = c.to_string();
        assert!(input.calculate(today()).is_err());
        let mut input = legacy_sample();
        input.data.markets[0].ath_source = c.to_string();
        assert!(input.calculate(today()).is_err());
        let mut input = legacy_sample();
        input.data.holdings[0].source = c.to_string();
        assert!(input.calculate(today()).is_err());
        let mut input = legacy_sample();
        input.data.source = c.to_string();
        assert!(input.calculate(today()).is_err());
    }
}
#[test]
fn visible_source_and_index_identity() {
    for c in [
        '\u{fff9}', '\u{fffa}', '\u{fffb}', '\u{fffc}', '\u{2800}', '\u{0600}',
    ] {
        let mut i = legacy_sample();
        i.plan.assets[1].index.push(c);
        assert!(i.calculate(today()).is_err());
        let mut i = legacy_sample();
        i.data.source = c.to_string();
        assert!(i.calculate(today()).is_err());
    }
    let mut i = legacy_sample();
    i.data.source = "架空\u{fe0f}".into();
    i.data.markets[0].ath_source = "資料\u{e0100}".into();
    i.calculate(today()).unwrap();
}
