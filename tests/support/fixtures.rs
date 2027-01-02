pub fn sample() -> Input {
    let mut input = legacy_sample();
    input.plan.strategy = Strategy::Inverse;
    input.plan.funding.clear();
    for a in &mut input.plan.assets {
        a.steps.clear();
        a.cap_bp = FULL;
    }
    input
}
pub fn legacy_sample() -> Input {
    let date = today().to_string();
    let source = "架空データ".to_string();
    let mut input = Input {
        plan: Plan {
            schedule:None,
            strategy: Strategy::Tiered,
            funding: CASH.into(),
            assets: vec![Asset {
                sensitivity: Sensitivity::One,
                name: CASH.into(),
                index: String::new(),
                base_bp: 2000,
                minimum_yen: 0, tolerance_bp: None,
            cap_bp: 10000,
                steps: vec![],
            }],
            products: vec![],
        },
        data: Data {
            date: date.clone(),
            source: source.clone(),
            cash: 200000,
            markets: vec![],
            holdings: vec![],positions:vec![],
        },
    };
    for (name, base, price, quantity) in [
        ("海の株式", 5000, 7800, 500000),
        ("森の債券", 3000, 9400, 300000),
    ] {
        let product = format!("{name}ファンド");
        input.plan.assets.push(Asset {
            sensitivity: Sensitivity::One,
            name: name.into(),
            index: format!("{name}指数・未調整終値・1倍"),
            base_bp: base,
            minimum_yen: 0, tolerance_bp: None,
            cap_bp: base + 1000,
            steps: vec![
                Step {
                    drop_bp: 1000,
                    add_bp: 500,
                },
                Step {
                    drop_bp: 2000,
                    add_bp: 1200,
                },
            ],
        });
        input.plan.products.push(Product {
            name: product.clone(),
            asset: name.into(),
            unit: Some(10000),
        });
        input.data.markets.push(Market {
            asset: name.into(),
            price,
            date: date.clone(),
            source: source.clone(),
            ath: 10000,
            ath_date: (today() - time::Duration::days(90)).to_string(),
            ath_source: source.clone(),
        });
        input.data.holdings.push(Holding {
            product,
            quantity,
            nav: 10000,
            date: date.clone(),
            source: source.clone(),
        });
    }
    input
}

pub fn weighted_sample() -> Input {
    let mut input = sample().current();
    for (n, p) in input.data.positions.iter_mut().enumerate() {
        let h=p.quote.as_mut().unwrap();
        h.peak = Some(Peak {
            nav: if n == 0 { 12821 } else { 10638 },
            date: (today() - time::Duration::days(30)).to_string(),
            source: "架空の最高値".into(),
        });
    }
    input
}
