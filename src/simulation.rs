use super::*;

record!(Shock {
    asset: String,
    drop_bp: u64
});
record!(Scenario {input:Input, shocks:Vec<Shock>});

#[derive(Debug, Serialize, PartialEq)]
pub struct Simulation {
    pub current: Outcome,
    pub simulated: Outcome,
    pub loss_yen: u64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Outcome {
    pub total: u64,
    pub report: Option<Report>,
    pub reason: Option<String>,
    pub funding: Option<Funding>,
    pub drawdown_bp: Vec<Option<u64>>,
    pub balances: Vec<(String, u64, Option<u64>, u64)>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Funding {
    pub buy: u64,
    pub sell: u64,
    pub required_cash: u64,
    pub shortfall_before_sales: u64,
    pub shortfall_after_sales: u64,
}

impl Outcome {
    fn new(i: &Input, day: Date, report: Option<Report>) -> Self {
        let total = i.total().unwrap();
        let funding = report.as_ref().map(|r| {
            let (mut buy, mut sell) = (0, 0);
            for row in r.rows.iter().filter(|row| row.asset != CASH) {
                if row.trade > 0 {
                    buy += row.trade as u64
                } else {
                    sell += row.trade.unsigned_abs()
                }
            }
            let required_cash = buy.saturating_sub(sell);
            Self::funding(buy, sell, required_cash, i.data.cash)
        });
        Self {
            total,
            reason: i.unavailable(day),
            drawdown_bp: i
                .plan
                .assets
                .iter()
                .enumerate()
                .map(|(n, a)| {
                    let row = &report.as_ref()?.rows[n];
                    (a.name != CASH && row.value > 0).then_some(row.drop_bp)
                })
                .collect(),
            report,
            funding,
            balances: i
                .balances()
                .into_iter()
                .map(|(a, v, bp, b)| (a, v, (total > 0).then_some(bp), b))
                .collect(),
        }
    }
    fn funding(buy: u64, sell: u64, required_cash: u64, cash: u64) -> Funding {
        Funding {
            buy,
            sell,
            required_cash,
            shortfall_before_sales: buy.saturating_sub(cash),
            shortfall_after_sales: required_cash.saturating_sub(cash),
        }
    }
}

impl Input {
    pub fn simulate(&self, day: Date, shocks: &[Shock]) -> Result<Simulation> {
        ensure!(
            self.plan.strategy == Strategy::Weighted,
            "商品別方式の記録が必要です"
        );
        ensure!(!self.data.missing(), "保有資産を登録してください");
        let report = self.evaluate(day)?;
        let current = Outcome::new(self, day, report);
        let mut names = HashSet::new();
        for shock in shocks {
            ensure!(
                shock.asset != CASH && self.plan.assets.iter().any(|a| a.name == shock.asset),
                "現金以外の登録資産を指定してください"
            );
            ensure!(names.insert(&shock.asset), "同じ資産を複数回指定できません");
            ensure!(shock.drop_bp < FULL, "追加下落率は0%以上100%未満です");
        }
        let mut after = self.clone();
        for pos in &mut after.data.positions {
            let product = self
                .plan
                .products
                .iter()
                .find(|p| p.name == pos.product)
                .unwrap();
            if let Some(s) = shocks.iter().find(|s| s.asset == product.asset) {
                pos.value = (u128::from(pos.value) * u128::from(FULL - s.drop_bp)
                    / u128::from(FULL)) as u64;
            }
        }
        let report = after.evaluate_shocked(day, shocks)?;
        let mut simulated = Outcome::new(&after, day, report);
        // A position rounded down to zero must not hide a missing original price.
        if simulated.report.is_some()
            && let Some(reason) = self.price_error(day)
        {
            simulated.report = None;
            simulated.drawdown_bp.fill(None);
            simulated.funding = None;
            simulated.reason = Some(reason);
        }
        Ok(Simulation {
            loss_yen: current.total - simulated.total,
            current,
            simulated,
        })
    }
}
