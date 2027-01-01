use super::*;
use num_bigint::BigUint;

// Scale every rational weight by the same denominator. This keeps yen
// allocations exact even at the maximum portfolio value and smallest price.
pub(super) fn weights(input: &Input, rows: &mut [Row]) -> Vec<BigUint> {
    let denominator: BigUint = input
        .data
        .markets
        .iter()
        .map(|m| BigUint::from(m.price))
        .product();
    let mut raw: Vec<BigUint> = input
        .plan
        .assets
        .iter()
        .map(|a| {
            let base = &denominator * a.base_bp;
            if a.name == CASH {
                return base;
            }
            let m = input
                .data
                .markets
                .iter()
                .find(|m| m.asset == a.name)
                .expect("validated market");
            base / m.price * m.ath
        })
        .collect();
    let mut free = FULL;
    let mut sum: BigUint = raw.iter().sum();
    for row in rows.iter_mut() {
        row.cap_applied = Some(false)
    }
    // Every fixed allocation can only increase the remaining scale factor.
    while let Some(n) = raw
        .iter()
        .enumerate()
        .position(|(n, w)| w * free > &sum * input.plan.assets[n].cap_bp)
    {
        free -= input.plan.assets[n].cap_bp;
        sum -= &raw[n];
        raw[n] = BigUint::default();
        rows[n].cap_applied = Some(true);
    }
    for (n, w) in raw.iter_mut().enumerate() {
        if rows[n].cap_applied == Some(true) {
            *w = &sum * input.plan.assets[n].cap_bp
        } else {
            *w *= free
        }
    }
    raw
}

pub(super) fn shares(total: u64, weights: &[BigUint]) -> Vec<u64> {
    let sum: BigUint = weights.iter().sum();
    let mut remainders = Vec::with_capacity(weights.len());
    let mut values = Vec::with_capacity(weights.len());
    for (index, w) in weights.iter().enumerate() {
        let scaled = w * total;
        values.push(u64::try_from(&scaled / &sum).expect("bounded by total"));
        remainders.push((index, scaled % &sum));
    }
    remainders.sort_by(|a, b| b.1.cmp(&a.1));
    for (index, _) in remainders
        .into_iter()
        .take((total - values.iter().sum::<u64>()) as usize)
    {
        values[index] += 1;
    }
    values
}

// Only the preview uses floating point. Keep other prices fixed and avoid
// subtraction of nearly equal weights when one asset dominates.
pub struct Curve {
    base: f64,
    cap: f64,
    // Each stage excludes one more capped peer. Suffix sums avoid cancellation.
    stages: Vec<(f64, f64, f64)>,
    pub drop: f64,
}
impl Curve {
    pub fn new(input: &Input, index: usize) -> Option<Self> {
        if input.plan.strategy.legacy() || index == 0 {
            return None;
        }
        let mut peers = Vec::new();
        let mut drop = None;
        for (n, a) in input.plan.assets.iter().enumerate() {
            let ratio = if n == 0 {
                1.
            } else {
                let m = input.data.markets.iter().find(|m| m.asset == a.name)?;
                if m.price == 0 || m.price > m.ath {
                    return None;
                }
                m.price as f64 / m.ath as f64
            };
            if n == index {
                drop = Some(1. - ratio)
            } else if a.base_bp > 0 {
                peers.push((a.base_bp as f64 / ratio, a.cap_bp as f64))
            }
        }
        peers.sort_by(|(w, c), (v, d)| (c / w).total_cmp(&(d / v)));
        let mut stages = vec![(0., 0., 0.); peers.len() + 1];
        let mut sum = 0.;
        for (n, (weight, cap)) in peers.into_iter().enumerate().rev() {
            sum += weight;
            stages[n] = (sum, weight, cap);
        }
        let a = input.plan.assets.get(index)?;
        Some(Self {
            base: a.base_bp as f64,
            cap: a.cap_bp as f64,
            stages,
            drop: drop?,
        })
    }
    pub fn target(&self, drop: f64) -> Option<f64> {
        if !(0.0..1.0).contains(&drop) {
            return None;
        }
        let own = self.base / (1. - drop);
        let mut free = FULL as f64;
        for &(others, weight, cap) in &self.stages {
            let sum = own + others;
            if sum == 0. {
                return Some(0.);
            }
            if weight * free <= cap * sum {
                return Some((own * free / sum).min(self.cap) / FULL as f64);
            }
            free -= cap;
        }
        None
    }
}
