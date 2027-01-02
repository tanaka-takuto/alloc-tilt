use super::*;
use num_bigint::BigUint;
use num_traits::ToPrimitive;

impl Plan {
    pub fn validate_schedule(&self) -> Result<()> {
        ensure!(
            self.assets
                .iter()
                .all(|a| a.base_bp <= a.cap_bp && a.cap_bp <= FULL),
            "基本配分と上限を確認してください"
        );
        ensure!(
            self.assets.iter().map(|a| a.base_bp).sum::<u64>() == FULL,
            "基本配分の合計を100%にしてください"
        );
        let Some(s) = &self.schedule else {
            return Ok(());
        };
        ensure!(
            self.strategy == Strategy::Weighted,
            "金額別の配分は商品別方式でのみ使えます"
        );
        ensure!(
            s.first_yen <= MAX,
            "最初の設定額は{MAX}円以下にしてください"
        );
        let mut previous = s.first_yen;
        for (n, p) in s.points.iter().enumerate() {
            let number = n + 2;
            ensure!(
                p.total_yen > previous && p.total_yen <= MAX,
                "設定 {number} の金額は前の設定額より大きく、{MAX}円以下にしてください"
            );
            previous = p.total_yen;
            ensure!(
                p.allocations.len() == self.assets.len(),
                "設定 {number} に全資産の配分が必要です"
            );
            for (a, v) in self.assets.iter().zip(&p.allocations) {
                ensure!(
                    a.name == v.asset,
                    "設定 {number} の資産名と順序を確認してください"
                );
                ensure!(
                    v.base_bp <= a.cap_bp,
                    "設定 {number} の{}の基本配分が上限を超えています",
                    a.name
                );
            }
            ensure!(
                p.allocations.iter().map(|v| v.base_bp).sum::<u64>() == FULL,
                "設定 {number} の基本配分の合計を100%にしてください"
            );
        }
        Ok(())
    }
    pub fn anchors(&self) -> Vec<u64> {
        self.schedule
            .iter()
            .flat_map(|s| std::iter::once(s.first_yen).chain(s.points.iter().map(|p| p.total_yen)))
            .collect()
    }
    pub fn allocation_at(&self, n: usize, index: usize) -> u64 {
        if n == 0 {
            self.assets[index].base_bp
        } else {
            self.schedule.as_ref().unwrap().points[n - 1].allocations[index].base_bp
        }
    }
    // Both coefficients have denominator width³. Compute each from its own
    // endpoint to retain even a one-yen offset on a very wide interval.
    pub(crate) fn base_weights(&self, total: u64) -> Vec<BigUint> {
        let anchors = self.anchors();
        let right = anchors.partition_point(|v| *v <= total);
        let left = right.saturating_sub(1);
        if right == 0 || right == anchors.len() || total == anchors[left] {
            return (0..self.assets.len())
                .map(|i| BigUint::from(self.allocation_at(left, i)))
                .collect();
        }
        let width = anchors[right] - anchors[left];
        let weight = |x: u64| BigUint::from(x).pow(2) * (3 * width - 2 * x);
        let l = weight(anchors[right] - total);
        let r = weight(total - anchors[left]);
        (0..self.assets.len())
            .map(|i| &l * self.allocation_at(left, i) + &r * self.allocation_at(right, i))
            .collect()
    }
    pub fn positive_bases(&self, total: u64) -> Vec<bool> {
        self.base_weights(total)
            .iter()
            .map(|v| v.bits() > 0)
            .collect()
    }
    pub fn base_bps(&self, total: u64) -> Vec<u64> {
        inverse::shares(FULL, &self.base_weights(total))
    }
    pub(crate) fn curve_bases(&self, total: u64) -> Vec<f64> {
        let weights = self.base_weights(total);
        let sum: BigUint = weights.iter().sum();
        weights
            .iter()
            .map(|v| v.to_f64().unwrap() * FULL as f64 / sum.to_f64().unwrap())
            .collect()
    }
}
