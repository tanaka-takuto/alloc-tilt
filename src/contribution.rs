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
    pub rebalance_at_deposit: Option<Rebalance>,
    pub rows: Vec<ContributionRow>,
}

#[derive(Debug, Serialize)]
pub struct ContributionRow {
    pub asset: String,
    pub reason_at_deposit: Reason,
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
        // The input has not been validated yet. Never sum unchecked JSON amounts.
        let available = self
            .data
            .positions
            .iter()
            .fold(MAX.saturating_sub(self.data.cash), |left, p| {
                left.saturating_sub(p.value)
            });
        ensure!(
            available > 0,
            "総資産が上限の{MAX}円以上です。追加投資はできません"
        );
        ensure!(
            deposit <= available,
            "入金後の総資産が上限の{MAX}円を超えます。追加投資額は1〜{available}円の整数で入力してください"
        );
        let mut funded = self.clone();
        funded.data.cash += deposit;
        let evaluated = funded.evaluate(day)?;
        let minimum: u64 = self
            .plan
            .assets
            .iter()
            .zip(self.balances())
            .map(|(asset, (_, current, _, _))| asset.minimum_yen.saturating_sub(current))
            .sum();
        ensure!(
            minimum <= deposit,
            "既存残高を維持して最低保有額を満たすには追加資金が{}円不足しています",
            minimum - deposit
        );
        let mut report = evaluated.with_context(|| {
            funded
                .unavailable(day)
                .unwrap_or_else(|| "保有資産を確認してください".into())
        })?;
        // Older reports can round a fractional cap upward. Only in that case,
        // redistribute whole yen without changing the plan's root precision.
        if report
            .rows
            .iter()
            .zip(&self.plan.assets)
            .any(|(row, asset)| row.target > asset.ceiling(report.total))
        {
            if let Some(reason) = self.plan.yen_constraint_error(report.total) {
                anyhow::bail!(reason);
            }
            let (_, targets, _) = bounds::allocate(&funded, &mut report.rows, report.total, &[])?;
            for (row, target) in report.rows.iter_mut().zip(targets) {
                row.target = target;
            }
        }
        let within = self.plan.has_tolerance() && report.rebalance == Some(Rebalance::Within);
        let remaining = deposit - minimum;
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
            // With no bands the normal report omits its per-asset decision.
            // Use the funded value (including the entire deposit for cash).
            let reason_at_deposit = if let Some(t) = &row.tolerance {
                t.reason
            } else if row.value < asset.minimum_yen {
                Reason::Minimum
            } else if row.value > asset.ceiling(report.total) {
                Reason::Cap
            } else if row.value == row.target {
                Reason::OnTarget
            } else {
                Reason::Unset
            };
            rows.push(ContributionRow {
                asset: row.asset.clone(),
                reason_at_deposit,
                current_yen: current,
                target_yen: row.target,
                added_yen: required,
                projected_yen: current + required,
                gap_yen: 0,
            });
        }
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
            rebalance_at_deposit: report.rebalance,
            rows,
        })
    }
}
