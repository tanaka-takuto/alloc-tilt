use super::*;
use num_bigint::BigUint;
use num_traits::Zero;

impl Asset {
    pub(super) fn ceiling(&self, total: u64) -> u64 {
        (total as u128 * self.cap_bp as u128 / FULL as u128) as u64
    }
}
impl Plan {
    pub(crate) fn has_minimum(&self) -> bool {
        self.assets.iter().any(|a| a.minimum_yen > 0)
    }
    pub(crate) fn constraint_error(&self, total: u64) -> Option<String> {
        if !self.needs_bounds() {
            return None;
        }
        self.yen_constraint_error(total)
    }
    pub(super) fn yen_constraint_error(&self, total: u64) -> Option<String> {
        let minimum: u64 = self.assets.iter().map(|a| a.minimum_yen).sum();
        if minimum > total {
            return Some(format!(
                "最低保有額の合計に対して総資産が{}円不足しています",
                minimum - total
            ));
        }
        let mut capacity = 0;
        let bases = self.base_weights(total);
        for (n, a) in self.assets.iter().enumerate() {
            let cap = a.ceiling(total);
            if a.minimum_yen > cap {
                return Some(format!(
                    "{} の配分上限は{cap}円です。最低保有額まで{}円不足しています",
                    a.name,
                    a.minimum_yen - cap
                ));
            }
            capacity += if bases[n].is_zero() {
                a.minimum_yen
            } else {
                cap
            };
        }
        (capacity < total).then(|| {
            format!(
                "配分できる資産の上限を円単位に切り捨てると、配分先が{}円分不足しています",
                total - capacity
            )
        })
    }
}

// At the provisional scale, clamping can raise some shares and lower others.
// If the clamped sum is too high the final scale must decrease, so only
// lower violations are permanent. In the opposite case fix only upper ones.
pub(super) fn allocate(
    input: &Input,
    rows: &mut [Row],
    total: u64,
    shocks: &[Shock],
) -> Result<(Vec<BigUint>, Vec<u64>, Option<Rebalance>)> {
    let mut precision = BigUint::from(10u64).pow(80);
    loop {
        let raw = weighted::raw_weights_at(input, rows, shocks, &precision)?;
        let result = allocate_at(&input.plan, rows, total, &raw.values);
        if raw.count == 0 {
            return Ok((result.weights, result.yen, result.decision));
        }

        // All exact root multipliers are >= 1. Truncation therefore leaves
        // each family between its estimate and (1 + 1/precision) times it.
        // The estimate and one vertex per family (increase by count/precision)
        // enclose this entire box. Proportional roots move together, preserving
        // exact ties. Only refine when a vertex changes a decision.
        let mut probe = rows.to_vec();
        let stable = (0..raw.count).all(|family| {
            let vertex = raw
                .values
                .iter()
                .zip(&raw.families)
                .map(|(w, group)| {
                    if *group == Some(family) {
                        w * (&precision + raw.count)
                    } else {
                        w * &precision
                    }
                })
                .collect::<Vec<_>>();
            let other = allocate_at(&input.plan, &mut probe, total, &vertex);
            result.same_cells(&other)
                && rows
                    .iter()
                    .zip(&probe)
                    .all(|(a, b)| a.tolerance == b.tolerance && a.cap_applied == b.cap_applied)
        });
        if stable {
            return Ok((result.weights, result.yen, result.decision));
        }
        precision = &precision * &precision;
    }
}

struct AllocationResult {
    weights: Vec<BigUint>,
    yen: Vec<u64>,
    decision: Option<Rebalance>,
    limits: Vec<(bool, bool)>,
    before_adjustment: Option<Vec<u64>>,
}
impl AllocationResult {
    // With the same binding limits, shares are linear fractions in the
    // raw weights with one positive denominator. Band tests and largest
    // remainder outcomes are linear inequalities after clearing it. For a
    // rounded vector y, residuals x-y differ by at most one, with ties
    // resolved by registration order. Each such region is convex.
    fn same_cells(&self, other: &Self) -> bool {
        self.limits == other.limits
            && self.yen == other.yen
            && self.before_adjustment == other.before_adjustment
            && [FULL, 10_000_000].iter().all(|&units| {
                inverse::shares(units, &self.weights) == inverse::shares(units, &other.weights)
            })
    }
}

fn allocate_at(plan: &Plan, rows: &mut [Row], total: u64, raw: &[BigUint]) -> AllocationResult {
    let mut limits = Vec::new();
    let mut before_adjustment = None;
    for row in rows.iter_mut() {
        row.yen_adjustment = None;
    }
    let assets = &plan.assets;
    let weights = solve(raw, assets, rows, total, FULL as u128, &mut limits);
    let mut yen = inverse::shares(total, &weights);
    // Keep fractional caps for the chart and ratios. Only resolve with whole
    // yen ceilings if largest-remainder rounding would breach a cap.
    if yen.iter().zip(assets).any(|(&v, a)| v > a.ceiling(total)) {
        let mut rounded_rows = rows.to_vec();
        let adjusted = inverse::shares(
            total,
            &solve(raw, assets, &mut rounded_rows, total, 1, &mut limits),
        );
        for ((row, old), new) in rows.iter_mut().zip(&yen).zip(&adjusted) {
            if old != new {
                row.yen_adjustment = Some(*new as i64 - *old as i64);
            }
        }
        before_adjustment = Some(yen);
        yen = adjusted;
    }
    let decision = plan
        .has_tolerance()
        .then(|| tolerance::judge(plan, rows, &weights, &yen, total));
    AllocationResult {
        weights,
        yen,
        decision,
        limits,
        before_adjustment,
    }
}
fn solve(
    raw: &[BigUint],
    assets: &[Asset],
    rows: &mut [Row],
    total: u64,
    scale: u128,
    limits: &mut Vec<(bool, bool)>,
) -> Vec<BigUint> {
    let upper = |a: &Asset| total as u128 * a.cap_bp as u128 * scale / FULL as u128;
    let lower = |a: &Asset| a.minimum_yen as u128 * scale;
    let total = total as u128 * scale;
    let mut fixed = vec![None; raw.len()];
    let mut free = total;
    for row in rows.iter_mut() {
        row.cap_applied = Some(false)
    }
    loop {
        let sum: BigUint = raw
            .iter()
            .zip(&fixed)
            .filter_map(|(w, f)| f.is_none().then_some(w))
            .sum();
        if sum.is_zero() || free == 0 {
            limits.extend(assets.iter().zip(&fixed).map(|(a, v)| {
                let val = v.unwrap_or(lower(a));
                (val == lower(a), val == upper(a))
            }));
            return assets
                .iter()
                .zip(fixed)
                .map(|(a, f)| BigUint::from(f.unwrap_or(lower(a))))
                .collect();
        }
        let mut result = Vec::new();
        let mut below = Vec::new();
        let mut above = Vec::new();
        for (n, a) in assets.iter().enumerate() {
            let value = &raw[n] * free;
            let lo = &sum * lower(a);
            let hi = &sum * upper(a);
            result.push(if let Some(v) = fixed[n] {
                &sum * v
            } else if value < lo {
                below.push(n);
                lo
            } else if value > hi {
                above.push(n);
                hi
            } else {
                value
            });
        }
        match result.iter().sum::<BigUint>().cmp(&(&sum * total)) {
            std::cmp::Ordering::Equal => {
                limits.extend(
                    assets
                        .iter()
                        .zip(&result)
                        .map(|(a, v)| (*v == &sum * lower(a), *v == &sum * upper(a))),
                );
                for n in above {
                    rows[n].cap_applied = Some(true)
                }
                return result;
            }
            std::cmp::Ordering::Greater => {
                for n in below {
                    fixed[n] = Some(lower(&assets[n]));
                    free -= lower(&assets[n]);
                }
            }
            std::cmp::Ordering::Less => {
                for n in above {
                    let v = upper(&assets[n]);
                    fixed[n] = Some(v);
                    rows[n].cap_applied = Some(true);
                    free -= v;
                }
            }
        }
    }
}
