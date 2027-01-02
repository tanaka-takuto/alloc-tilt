use super::*;
use num_bigint::BigUint;
use num_rational::Ratio;
use num_traits::{One, ToPrimitive, Zero};
type Fraction = Ratio<BigUint>;

impl Input {
    // Only called on validated records. Preserve legacy per-product rounding.
    pub fn current(&self) -> Self {
        let mut i = self.clone();
        if self.plan.strategy != Strategy::Weighted {
            i.plan.strategy = Strategy::Weighted;
            i.plan.funding.clear();
            for a in &mut i.plan.assets {
                a.index.clear();
                a.steps.clear()
            }
            i.data.markets.clear();
            for p in &mut i.plan.products {
                let h = self
                    .data
                    .holdings
                    .iter()
                    .find(|h| h.product == p.name)
                    .unwrap();
                i.data.positions.push(Position {
                    product: p.name.clone(),
                    value: h.valuation(p.unit.take().unwrap()).unwrap(),
                    quote: Some(Quote {
                        nav: h.nav,
                        date: h.date.clone(),
                        source: h.source.clone(),
                        peak: None,
                    }),
                });
            }
            i.data.holdings.clear();
        }
        i
    }
    pub fn total(&self) -> Option<u64> {
        if self.data.missing() {
            return None;
        }
        Some(
            self.current()
                .data
                .positions
                .iter()
                .map(|p| p.value)
                .sum::<u64>()
                + self.data.cash,
        )
    }
    pub fn balances(&self) -> Vec<(String, u64, u64, u64)> {
        let i = self.current();
        let values: Vec<_> = i
            .plan
            .assets
            .iter()
            .map(|a| {
                if a.name == CASH {
                    i.data.cash
                } else {
                    i.plan
                        .products
                        .iter()
                        .filter(|p| p.asset == a.name)
                        .filter_map(|p| i.data.positions.iter().find(|h| h.product == p.name))
                        .map(|p| p.value)
                        .sum()
                }
            })
            .collect();
        let bases = i.plan.base_bps(values.iter().sum());
        let ratios = distribute(FULL, &values);
        i.plan
            .assets
            .iter()
            .zip(values)
            .zip(ratios)
            .enumerate()
            .map(|(n, ((a, v), bp))| (a.name.clone(), v, bp, bases[n]))
            .collect()
    }
    pub fn minimum_error(&self) -> Option<String> {
        if self.data.missing() {
            return self
                .plan
                .assets
                .iter()
                .find(|a| a.cap_bp == 0 && a.minimum_yen > 0)
                .map(|a| {
                    format!(
                        "{} の上限は0%です。最低保有額まで{}円不足しています",
                        a.name, a.minimum_yen
                    )
                });
        }
        self.plan.constraint_error(self.total()?)
    }
    pub fn unavailable(&self, day: Date) -> Option<String> {
        if self.plan.needs_bounds()
            && let Some(reason) = self.minimum_error()
        {
            if !self.data.missing() && fresh(&self.data.date, &self.data.source, day).is_err() {
                return Some(format!("{reason}。保有状況の確認日を更新してください"));
            }
            return Some(reason);
        }
        if self.data.missing() {
            return Some("配分設定のみです。保有資産を登録してください".into());
        }
        if self.plan.strategy != Strategy::Weighted {
            return Some("旧方式の記録です。商品ごとに最高値を登録してください".into());
        }
        if fresh(&self.data.date, &self.data.source, day).is_err() {
            return Some("保有状況の確認日を更新してください".into());
        }
        let total = self.total()?;

        if total == 0 {
            return Some("総資産が0円です".into());
        }
        if let Some(reason) = self.price_error(day) {
            return Some(reason);
        }
        self.balances()
            .into_iter()
            .zip(self.plan.base_weights(total))
            .find(|((a, v, _, _), base)| {
                a != CASH && *v == 0 && (!base.is_zero() || self.plan.schedule.is_none())
            })
            .map(|((a, _, _, _), _)| format!("{a} は保有なし、または評価額が0円です"))
    }
    pub(crate) fn price_error(&self, day: Date) -> Option<String> {
        for pos in self.data.positions.iter().filter(|p| p.value > 0) {
            let Some(q) = &pos.quote else {
                return Some(format!("{} の現在値と最高値が未登録です", pos.product));
            };
            if q.peak.is_none() {
                return Some(format!("{} の最高値が未登録です", pos.product));
            }
            if fresh(&q.date, &q.source, day).is_err() {
                return Some(format!("{} の価格を更新してください", pos.product));
            }
        }
        None
    }
    fn remaining(&self, asset: &str, previous: Option<&Self>) -> Option<Fraction> {
        if asset == CASH {
            return Some(Fraction::one());
        }
        let mut sum = Fraction::zero();
        let mut total = 0u128;
        for p in self.plan.products.iter().filter(|p| p.asset == asset) {
            if previous.is_some_and(|old| !old.plan.products.contains(p)) {
                return None;
            }
            let value = previous
                .unwrap_or(self)
                .data
                .positions
                .iter()
                .find(|h| h.product == p.name)?
                .value;
            if value == 0 {
                continue;
            }
            let h = self
                .data
                .positions
                .iter()
                .find(|h| h.product == p.name)?
                .quote
                .as_ref()?;
            let peak = h.peak.as_ref()?;
            if peak.nav < h.nav || h.nav == 0 {
                return None;
            }
            total += u128::from(value);
            sum += Fraction::new(BigUint::from(value) * h.nav, BigUint::from(peak.nav));
        }
        if total == 0 {
            return None;
        }
        Some(sum / BigUint::from(total))
    }
    pub(crate) fn remaining_float(&self, asset: &str) -> Option<f64> {
        self.remaining(asset, None)?.to_f64()
    }
    pub fn change(&self, old: &Self, asset: &str) -> Option<Change> {
        if asset == CASH
            || self.plan.strategy != Strategy::Weighted
            || old.plan.strategy != Strategy::Weighted
        {
            return None;
        }
        if old
            .plan
            .products
            .iter()
            .filter(|p| p.asset == asset)
            .any(|p| !self.plan.products.contains(p))
        {
            return None;
        }
        let drop = |fraction: Fraction| {
            ((Fraction::one() - fraction) * BigUint::from(10_000_000u64))
                .to_integer()
                .to_i64()
        };
        let previous = drop(old.remaining(asset, None)?)?;
        let fixed = drop(self.remaining(asset, Some(old))?)?;
        let current = drop(self.remaining(asset, None)?)?;
        Some(Change {
            price_pt_1e5: fixed - previous,
            composition_pt_1e5: current - fixed,
        })
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Change {
    pub price_pt_1e5: i64,
    pub composition_pt_1e5: i64,
}

pub(super) fn rational_root(v: &Fraction) -> Option<Fraction> {
    let n = v.numer().sqrt();
    if &n * &n != *v.numer() {
        return None;
    }
    let d = v.denom().sqrt();
    (&d * &d == *v.denom()).then(|| Fraction::new(n, d))
}

// Use one approximation per family of proportional roots. Their ratios
// remain exact, including when the common irrational factor cancels out.
fn shared_root(v: &Fraction, roots: &mut Vec<(Fraction, Fraction)>, scale: &BigUint) -> Fraction {
    if let Some(root) = rational_root(v) {
        return root;
    }
    for (known, root) in roots.iter() {
        if let Some(factor) = rational_root(&(v / known)) {
            return root * factor;
        }
    }
    let root = scaled_root(v, scale);
    roots.push((v.clone(), root.clone()));
    root
}
fn scaled_root(v: &Fraction, scale: &BigUint) -> Fraction {
    Fraction::new(
        (v.numer() * scale * scale / v.denom()).sqrt(),
        scale.clone(),
    )
}

pub(super) struct RawWeights {
    pub values: Vec<BigUint>,
    pub squares: Option<Vec<Fraction>>,
}
pub(super) fn raw_weights(input: &Input, rows: &mut [Row], shocks: &[Shock]) -> Result<RawWeights> {
    let mut weights = Vec::new();
    let mut roots = Vec::new();
    let mut squares = (input.plan.has_tolerance()
        && input
            .plan
            .assets
            .iter()
            .any(|a| matches!(a.sensitivity, Sensitivity::Half | Sensitivity::OneHalf)))
    .then(Vec::new);
    let scale = BigUint::from(10u64).pow(80);
    let bases = input.plan.base_weights(rows.iter().map(|r| r.value).sum());
    for ((asset, row), base) in input.plan.assets.iter().zip(rows).zip(bases) {
        if row.value == 0 && base.is_zero() && asset.name != CASH {
            weights.push(Fraction::zero());
            if let Some(squares) = &mut squares {
                squares.push(Fraction::zero());
            }
            continue;
        }
        let remaining = input.remaining(&asset.name, None).with_context(|| {
            format!(
                "{} の保有なし、または評価額が0円です。下落率を計算できません",
                asset.name
            )
        })?;
        // All quotes in an asset share the factor. Apply it exactly after
        // weighting by the simulated yen values, without rounding NAV or changing ATH.
        let remaining = match shocks.iter().find(|s| s.asset == asset.name) {
            Some(s) => remaining * Fraction::new((FULL - s.drop_bp).into(), FULL.into()),
            None => remaining,
        };
        row.drop_bp = ((Fraction::one() - &remaining) * BigUint::from(FULL))
            .to_integer()
            .to_u64()
            .unwrap();
        let multiplier = remaining.recip();
        if let Some(squares) = &mut squares {
            let power = match asset.sensitivity {
                Sensitivity::Zero => 0,
                Sensitivity::Half => 1,
                Sensitivity::One => 2,
                Sensitivity::OneHalf => 3,
                Sensitivity::Two => 4,
            };
            squares.push(multiplier.pow(power) * base.pow(2));
        }
        let weight = match asset.sensitivity {
            Sensitivity::Zero => Fraction::one(),
            Sensitivity::One => multiplier,
            Sensitivity::Two => &multiplier * &multiplier,
            Sensitivity::Half | Sensitivity::OneHalf => {
                let root = if squares.is_some() {
                    shared_root(&multiplier, &mut roots, &scale)
                } else {
                    // Keep the original rounding for historical snapshots.
                    scaled_root(&multiplier, &scale)
                };
                if asset.sensitivity == Sensitivity::Half {
                    root
                } else {
                    root * multiplier
                }
            }
        };
        weights.push(weight * base);
    }
    let common: BigUint = weights.iter().map(Fraction::denom).product();
    Ok(RawWeights {
        squares,
        values: weights
            .iter()
            .map(|w| w.numer() * (&common / w.denom()))
            .collect(),
    })
}
