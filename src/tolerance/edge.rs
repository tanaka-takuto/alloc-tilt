use super::*;

// Units are yen × FULL. At the scale where asset i would reach the
// boundary, compare the sum of all clamped shares with the portfolio.
// A surplus means the true scale must be smaller, and vice versa.
pub(super) fn compare(
    plan: &Plan,
    squares: &[Ratio<BigUint>],
    i: usize,
    total: u64,
    edge: u128,
) -> Ordering {
    let limits = |a: &Asset| {
        (
            u128::from(a.minimum_yen) * u128::from(FULL),
            u128::from(total) * u128::from(a.cap_bp),
        )
    };
    let (lo, hi) = limits(&plan.assets[i]);
    if squares[i].is_zero() || edge < lo {
        return lo.cmp(&edge);
    }
    if edge > hi {
        return Ordering::Less;
    }
    let scale = Ratio::from_integer(BigUint::from(edge).pow(2)) / &squares[i];
    let mut fixed = 0u128;
    let mut roots = Vec::new();
    for (a, square) in plan.assets.iter().zip(squares) {
        let (min, max) = limits(a);
        let v = square * &scale;
        if v.numer() <= &(v.denom() * BigUint::from(min).pow(2)) {
            fixed += min;
        } else if v.numer() >= &(v.denom() * BigUint::from(max).pow(2)) {
            fixed += max;
        } else {
            roots.push(v);
        }
    }
    let target = BigUint::from(total) * FULL;
    let order = compare_sum(fixed, &roots, target).reverse();
    match order {
        Ordering::Less if edge == lo => Ordering::Equal,
        Ordering::Greater if edge == hi => Ordering::Equal,
        _ => order,
    }
}

// Bound each positive radical from below and above. A sum of positive
// square roots of rationals is rational only if each root is rational.
// Extract those first so equality terminates without an epsilon.
fn compare_sum(fixed: u128, roots: &[Ratio<BigUint>], target: BigUint) -> Ordering {
    let mut rational = Ratio::from_integer(BigUint::from(fixed));
    let mut irrational = Vec::new();
    for v in roots {
        if let Some(root) = weighted::rational_root(v) {
            rational += root;
        } else {
            irrational.push(v);
        }
    }
    let target = Ratio::from_integer(target);
    if irrational.is_empty() {
        return rational.cmp(&target);
    }
    if rational >= target {
        return Ordering::Greater;
    }
    let remaining = target - rational;
    let mut bits = 256usize;
    loop {
        let lower: BigUint = irrational
            .iter()
            .map(|v| ((v.numer() << (2 * bits)) / v.denom()).sqrt())
            .sum();
        let threshold = remaining.numer() << bits;
        if &lower * remaining.denom() >= threshold {
            return Ordering::Greater;
        }
        if (lower + irrational.len()) * remaining.denom() <= threshold {
            return Ordering::Less;
        }
        bits *= 2;
    }
}
