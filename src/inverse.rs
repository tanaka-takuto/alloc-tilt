use super::*;
use num_bigint::BigUint;

// Scale every rational weight by the same denominator. This keeps yen
// allocations exact even at the maximum portfolio value and smallest price.
pub(super) fn weights(input: &Input, rows: &mut [Row]) -> Vec<BigUint> {
    let mut radicals: Vec<(u128, BigUint)> = Vec::new();
    let scale = BigUint::from(10u64).pow(80);
    let denominator: BigUint = input
        .data
        .markets
        .iter()
        .map(|m| BigUint::from(m.price).pow(2))
        .product();
    let factors: Vec<(BigUint, u128)> = input
        .plan
        .assets
        .iter()
        .map(|a| {
            let base = &denominator * a.base_bp;
            if a.name == CASH {
                return (base * &scale, 1);
            }
            let m = input
                .data
                .markets
                .iter()
                .find(|m| m.asset == a.name)
                .expect("validated market");
            use Sensitivity::*;
            match a.sensitivity {
                Zero => (base * &scale, 1),
                One => (base / m.price * m.ath * &scale, 1),
                Two => (base / m.price / m.price * m.ath * m.ath * &scale, 1),
                Half | OneHalf => {
                    // sqrt(ATH / price) = sqrt(ATH * price) / price.
                    // Reuse proportional roots to keep equal shares exactly tied.
                    let r = m.ath as u128 * m.price as u128;
                    let mut factor = base / m.price;
                    if a.sensitivity == OneHalf {
                        factor = factor / m.price * m.ath
                    }
                    let (root, divisor) = scaled_root(r, &scale, &mut radicals);
                    (factor * root, divisor)
                }
            }
        })
        .collect();
    let common: BigUint = factors.iter().map(|(_, d)| BigUint::from(*d)).product();
    let raw: Vec<BigUint> = factors
        .into_iter()
        .map(|(v, d)| v * (&common / d))
        .collect();
    capped(input, rows, raw)
}
pub(super) fn weighted(input: &Input, rows: &mut [Row], shocks: &[Shock]) -> Result<Vec<BigUint>> {
    let raw = weighted::raw_weights(input, rows, shocks)?.values;
    Ok(capped(input, rows, raw))
}
fn capped(input: &Input, rows: &mut [Row], mut raw: Vec<BigUint>) -> Vec<BigUint> {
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

fn scaled_root(r: u128, scale: &BigUint, roots: &mut Vec<(u128, BigUint)>) -> (BigUint, u128) {
    let natural = r.isqrt();
    if natural * natural == r {
        return (scale * natural, 1);
    }
    for (known, root) in roots.iter() {
        let (mut a, mut b) = (r, *known);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let (num, den) = (r / a, known / a);
        if num.isqrt().pow(2) == num && den.isqrt().pow(2) == den {
            return (root * num.isqrt(), den.isqrt());
        }
    }
    let root = (scale * scale * r).sqrt();
    roots.push((r, root.clone()));
    (root, 1)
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
struct Limits {
    total: u64,
    own_min: f64,
    own_max: f64,
    peers: Vec<(f64, f64, f64)>,
}
impl Limits {
    // Search the plotted share directly. Even extreme price multipliers
    // cannot expand the search interval beyond [0,1].
    fn target(&self, own: f64) -> f64 {
        if own == 0. {
            return self.own_min;
        }
        let (mut lo, mut hi) = (self.own_min, self.own_max);
        for _ in 0..54 {
            let x = (lo + hi) / 2.;
            let others: f64 = self
                .peers
                .iter()
                .map(|&(w, min, max)| (x * w / own).clamp(min, max))
                .sum();
            if x + others > 1. { hi = x } else { lo = x }
        }
        lo
    }
}
pub struct Curve {
    limits: Option<Limits>,
    base: f64,
    cap: f64,
    // Each stage excludes one more capped peer. Suffix sums avoid cancellation.
    stages: Vec<(f64, f64, f64)>,
    pub drop: f64,
    ratio: f64,
    sensitivity: Sensitivity,
}
impl Curve {
    pub fn new(input: &Input, index: usize) -> Option<Self> {
        if input.plan.strategy.legacy() || index == 0 {
            return None;
        }
        input.plan.validate_schedule().ok()?;
        let total = input.total()?;
        if total == 0 || input.plan.constraint_error(total).is_some() {
            return None;
        }
        let bases = input.plan.curve_bases(total);
        let mut limits = if input.plan.has_minimum() {
            let a = input.plan.assets.get(index)?;
            Some(Limits {
                total,
                own_min: a.minimum_yen as f64 / total as f64,
                own_max: a.cap_bp as f64 / FULL as f64,
                peers: vec![],
            })
        } else {
            None
        };
        let mut peers = Vec::new();
        let mut current = None;
        for (n, a) in input.plan.assets.iter().enumerate() {
            let base = bases[n];
            let ratio = if n == 0 || (base == 0. && n != index) {
                1.
            } else if input.plan.strategy == Strategy::Weighted {
                input.remaining_float(&a.name)?
            } else {
                let m = input.data.markets.iter().find(|m| m.asset == a.name)?;
                if m.price == 0 || m.price > m.ath {
                    return None;
                }
                m.price as f64 / m.ath as f64
            };
            if n == index {
                current = Some(ratio)
            } else if let Some(limits) = &mut limits {
                let total = limits.total;
                limits.peers.push((
                    base * a.sensitivity.multiplier(1. / ratio),
                    a.minimum_yen as f64 / total as f64,
                    a.cap_bp as f64 / FULL as f64,
                ));
            } else if base > 0. {
                peers.push((base * a.sensitivity.multiplier(1. / ratio), a.cap_bp as f64))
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
            limits,
            base: bases[index],
            cap: a.cap_bp as f64,
            stages,
            drop: 1. - current?,
            ratio: current?,
            sensitivity: a.sensitivity,
        })
    }
    pub fn points(&self) -> Vec<(f64, f64)> {
        let mut drops: Vec<_> = (0..=400)
            .map(|j| 1. - (1. - j as f64 / 401.).powi(4))
            .collect();
        drops.extend((32..=53).map(|n| 1. - 2f64.powi(-n)));
        drops.push(self.drop);
        drops.sort_by(f64::total_cmp);
        drops.dedup();
        drops
            .into_iter()
            .filter_map(|x| Some((x, self.target(x)?)))
            .collect()
    }
    pub fn target(&self, drop: f64) -> Option<f64> {
        if !(0.0..1.0).contains(&drop) {
            return None;
        }
        // Subtracting a near-total drawdown from one loses price precision.
        let ratio = if drop == self.drop {
            self.ratio
        } else {
            1. - drop
        };
        let own = self.base * self.sensitivity.multiplier(1. / ratio);
        if let Some(limits) = &self.limits {
            return Some(limits.target(own));
        }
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

impl Sensitivity {
    /// Round at half a unit in the fifth decimal place, even for a 32-digit multiplier.
    pub fn display_multiplier(self, ath: u64, price: u64) -> String {
        if price == 0 || price > ath || ath > MAX {
            return "計算不可".into();
        }
        let power = self as u32;
        let twice = (BigUint::from(ath).pow(power) * 200_000u64.pow(2)
            / BigUint::from(price).pow(power))
        .sqrt();
        let units = u128::try_from(twice)
            .expect("bounded by MAX squared times 200000")
            .div_ceil(2);
        format!("{}.{:05}", units / 100000, units % 100000)
    }
}
