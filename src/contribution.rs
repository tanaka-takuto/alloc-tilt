use super::*;

record!(ContributionRequest {
    input: Input,
    deposit_yen: u64
});
#[derive(Debug, Serialize)]
pub struct Contribution {
    pub deposit_yen: u64,
    pub total_yen: u64,
    pub purchases_yen: u64,
    pub retained_yen: u64,
    pub within_at_deposit: bool,
    pub rows: Vec<ContributionRow>,
}

#[derive(Debug, Serialize)]
pub struct ContributionRow {
    pub asset: String,
    pub current_yen: u64,
    pub target_yen: u64,
    pub added_yen: u64,
    pub projected_yen: u64,
    pub gap_yen: i64,
}

impl Input {
    /// Keep all existing balances, including cash. Only the deposit can move.
    pub fn contribution(&self, day: Date, deposit: u64) -> Result<Contribution> {
        ensure!(
            (1..=MAX).contains(&deposit),
            "追加投資額は1〜{MAX}円の整数で入力してください"
        );
        ensure!(
            self.plan.strategy == Strategy::Weighted && !self.data.missing(),
            "現行方式で保有資産を登録してください"
        );
        let mut funded = self.clone();
        funded.data.cash = self
            .data
            .cash
            .checked_add(deposit)
            .context("現金が上限を超えています")?;
        // Use whole-yen cap enforcement even for plans predating tolerance.
        // A zero-width band cannot suppress any nonzero gap on these plans.
        if !funded.plan.needs_bounds()
            && let Some(cash) = funded.plan.assets.first_mut()
        {
            cash.tolerance_bp = Some(0);
        }
        let report = funded.calculate(day)?;
        let within = self.plan.has_tolerance() && report.rebalance == Some(Rebalance::Within);
        let mut remaining = deposit;
        let mut rows = Vec::new();
        let mut deficits = Vec::new();
        for (row, asset) in report.rows.iter().zip(&self.plan.assets) {
            let current = if row.asset == CASH {
                self.data.cash
            } else {
                row.value
            };
            let excess = current.saturating_sub(asset.ceiling(report.total));
            ensure!(
                excess == 0,
                "{} が入金後も上限を{excess}円超えます。既存残高を維持したままでは配分できません",
                row.asset
            );
            let required = asset.minimum_yen.saturating_sub(current);
            deficits.push(row.target.saturating_sub(current + required));
            rows.push(ContributionRow {
                asset: row.asset.clone(),
                current_yen: current,
                target_yen: row.target,
                added_yen: required,
                projected_yen: current + required,
                gap_yen: 0,
            });
        }
        let minimum: u64 = rows.iter().map(|r| r.added_yen).sum();
        ensure!(
            minimum <= deposit,
            "最低保有額を満たすには追加資金が{}円不足しています",
            minimum - deposit
        );
        remaining -= minimum;
        let extras = if within {
            let mut cash_only = vec![0; rows.len()];
            cash_only[0] = remaining;
            cash_only
        } else {
            distribute(remaining, &deficits)
        };
        for (row, extra) in rows.iter_mut().zip(extras) {
            row.added_yen += extra;
            row.projected_yen += extra;
            row.gap_yen = row.target_yen as i64 - row.projected_yen as i64;
        }
        let retained_yen = rows[0].added_yen;
        Ok(Contribution {
            deposit_yen: deposit,
            total_yen: report.total,
            purchases_yen: deposit - retained_yen,
            retained_yen,
            within_at_deposit: within,
            rows,
        })
    }
}
