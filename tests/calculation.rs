use alloc_tilt::*;
#[test]
fn cap_and_threshold() {
    let mut i = sample();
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
    let mut i = sample();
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
        |i| i.data.markets[0].ath_date = "2099-01-01".into(),
        |i| i.data.holdings[0].date = (today() - time::Duration::days(8)).to_string(),
        |i| i.data.source.clear(),
        |i| i.plan.products[0].unit = 0,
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
        let mut i = sample();
        change(&mut i);
        assert!(i.calculate(today()).is_err())
    }
}
