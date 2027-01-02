use super::*;
use num_bigint::BigUint;
use num_rational::Ratio;
use num_traits::Zero;
use std::cmp::Ordering;
mod edge;

// Only an omitted field may represent an absent setting or result.
pub(super) fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl Plan {
    pub fn has_tolerance(&self) -> bool {
        self.assets.iter().any(|a| a.tolerance_bp.is_some())
    }
    pub(super) fn needs_bounds(&self) -> bool {
        self.has_minimum() || self.schedule.is_some() || self.has_tolerance()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Rebalance {
    Within,
    ToTarget,
    Rounded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Reason {
    Below,
    Above,
    Minimum,
    Cap,
    Unset,
    OnTarget,
    Within,
    Funding,
}

impl TryFrom<String> for Rebalance {
    type Error = &'static str;
    fn try_from(s: String) -> std::result::Result<Self, Self::Error> {
        match s.as_str() {
            "within" => Ok(Self::Within),
            "to_target" => Ok(Self::ToTarget),
            "rounded" => Ok(Self::Rounded),
            _ => Err("リバランス判定が不正です"),
        }
    }
}
impl TryFrom<String> for Reason {
    type Error = &'static str;
    fn try_from(s: String) -> std::result::Result<Self, Self::Error> {
        match s.as_str() {
            "below" => Ok(Self::Below),
            "above" => Ok(Self::Above),
            "minimum" => Ok(Self::Minimum),
            "cap" => Ok(Self::Cap),
            "unset" => Ok(Self::Unset),
            "on_target" => Ok(Self::OnTarget),
            "within" => Ok(Self::Within),
            "funding" => Ok(Self::Funding),
            _ => Err("許容範囲の判定が不正です"),
        }
    }
}

record!(Tolerance { #[serde(default,deserialize_with="present",skip_serializing_if="Option::is_none")] width_bp:Option<u64>, gap_yen:i64, reason:Reason });

// Compare value / total to weight / sum before rounding either percentage or yen.
pub(super) fn judge(
    plan: &Plan,
    rows: &mut [Row],
    weights: &[BigUint],
    squares: Option<&[Ratio<BigUint>]>,
    targets: &[u64],
    total: u64,
) -> Rebalance {
    let sum: BigUint = weights.iter().sum();
    let mut trigger = false;
    let mut movable = false;
    for (index, (((row, asset), weight), &target)) in rows
        .iter_mut()
        .zip(&plan.assets)
        .zip(weights)
        .zip(targets)
        .enumerate()
    {
        let gap_yen = target as i64 - row.value as i64;
        movable |= gap_yen != 0;
        let reason = if row.value < asset.minimum_yen {
            Reason::Minimum
        } else if row.value > asset.ceiling(total) {
            Reason::Cap
        } else if let Some(width) = asset.tolerance_bp {
            let current = u128::from(row.value) * u128::from(FULL);
            let margin = u128::from(total) * u128::from(width);
            let compare = |edge: u128| {
                let ideal = weight * total * FULL;
                let threshold = &sum * edge;
                // 80 decimal digits in each root give relative error < 1e-80.
                // Clamped proportional shares move by at most the ratio of
                // the largest and smallest relative changes. Even at MAX*FULL
                // the absolute error is below 1e-59. Resolve close calls exactly.
                let (lo, hi) = if ideal < threshold {
                    (&ideal, &threshold)
                } else {
                    (&threshold, &ideal)
                };
                if let Some(squares) = squares
                    && ((hi - lo) << 128usize) <= sum
                {
                    edge::compare(plan, squares, index, total, edge)
                } else {
                    ideal.cmp(&threshold)
                }
            };
            if compare(current + margin) == Ordering::Greater {
                Reason::Below
            } else if current > margin && compare(current - margin) == Ordering::Less {
                Reason::Above
            } else {
                Reason::Within
            }
        } else if gap_yen != 0 {
            Reason::Unset
        } else {
            Reason::OnTarget
        };
        trigger |= !matches!(reason, Reason::Within | Reason::OnTarget);
        row.tolerance = Some(Tolerance {
            width_bp: asset.tolerance_bp,
            gap_yen,
            reason,
        });
    }
    if !trigger {
        return Rebalance::Within;
    }
    if !movable {
        return Rebalance::Rounded;
    }
    for row in rows {
        if let Some(t) = &mut row.tolerance
            && t.reason == Reason::Within
            && t.gap_yen != 0
        {
            t.reason = Reason::Funding;
        }
    }
    Rebalance::ToTarget
}
