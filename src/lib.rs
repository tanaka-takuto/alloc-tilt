use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use time::{Date, OffsetDateTime, macros::format_description};

// Serde also accepts positional arrays for structs. Require keys even for
// nested records so quantity and NAV cannot silently change places.
fn named_record<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    struct Object<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Object<T> {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a JSON object")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            map: A,
        ) -> std::result::Result<T, A::Error> {
            T::deserialize(serde::de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(Object(std::marker::PhantomData))
}

mod bounds;
pub use contribution::{Contribution, ContributionRequest, ContributionRow};
pub use tolerance::{Reason, Rebalance, Tolerance};
mod inverse;
mod weighted;
pub use inverse::Curve;
pub use weighted::Change;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum Strategy {
    #[default]
    Tiered,
    Inverse,
    Weighted,
}
impl TryFrom<String> for Strategy {
    type Error = &'static str;
    fn try_from(s: String) -> std::result::Result<Self, Self::Error> {
        match s.as_str() {
            "weighted" => Ok(Self::Weighted),
            "inverse" => Ok(Self::Inverse),
            "tiered" => Ok(Self::Tiered),
            _ => Err("戦略を確認してください"),
        }
    }
}
impl Strategy {
    pub fn legacy(&self) -> bool {
        *self == Self::Tiered
    }
    pub fn version(self) -> u32 {
        match self {
            Self::Tiered => 1,
            Self::Inverse => 2,
            Self::Weighted => 4,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Box<serde_json::value::RawValue>", into = "f64")]
pub enum Sensitivity {
    Zero,
    Half,
    #[default]
    One,
    OneHalf,
    Two,
}
impl Sensitivity {
    pub const VALUES: [Self; 5] = [Self::Zero, Self::Half, Self::One, Self::OneHalf, Self::Two];
    pub fn standard(&self) -> bool {
        *self == Self::One
    }
    pub fn multiplier(self, ratio: f64) -> f64 {
        match self {
            Self::Zero => 1.,
            Self::Half => ratio.sqrt(),
            Self::One => ratio,
            Self::OneHalf => ratio * ratio.sqrt(),
            Self::Two => ratio * ratio,
        }
    }
}
impl From<Sensitivity> for f64 {
    fn from(v: Sensitivity) -> f64 {
        v as u8 as f64 / 2.
    }
}
impl TryFrom<Box<serde_json::value::RawValue>> for Sensitivity {
    type Error = &'static str;
    fn try_from(v: Box<serde_json::value::RawValue>) -> std::result::Result<Self, Self::Error> {
        // Validate the written decimal before floating-point parsing could turn
        // an invalid value just outside a detent into a permitted exponent.
        let (whole, fraction) = v.get().split_once('.').unwrap_or((v.get(), ""));
        match (whole, fraction.trim_end_matches('0')) {
            ("0", "") => Ok(Self::Zero),
            ("0", "5") => Ok(Self::Half),
            ("1", "") => Ok(Self::One),
            ("1", "5") => Ok(Self::OneHalf),
            ("2", "") => Ok(Self::Two),
            _ => Err("感応度は0から2まで0.5刻みの数値です"),
        }
    }
}
macro_rules! record {
    ($name:ident {$( $(#[$attr:meta])* $field:ident:$ty:ty),* $(,)?}) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        pub struct $name {$( $(#[$attr])* pub $field:$ty),*}
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d:D) -> std::result::Result<Self,D::Error> {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Fields {$( $(#[$attr])* $field:$ty),*}
                let Fields {$($field),*} = named_record(d)?;
                Ok(Self {$($field),*})
            }
        }
    };
}
record!(Plan { #[serde(default,skip_serializing_if="Strategy::legacy")] strategy:Strategy, funding:String, assets:Vec<Asset>, products:Vec<Product>, #[serde(default,skip_serializing_if="Option::is_none")] schedule:Option<Schedule> });
record!(Schedule {first_yen:u64, points:Vec<AllocationPoint>});
record!(AllocationPoint { total_yen:u64, allocations:Vec<Allocation> });
mod schedule;
mod simulation;
mod tolerance;
pub use simulation::*;
record!(Allocation {
    asset: String,
    base_bp: u64
});
fn is_zero(n: &u64) -> bool {
    *n == 0
}
fn unlimited() -> u64 {
    FULL
}
record!(Asset {name:String, index:String, base_bp:u64, #[serde(default="unlimited")]cap_bp:u64, #[serde(default,skip_serializing_if="is_zero")]minimum_yen:u64, #[serde(default,deserialize_with="tolerance::present",skip_serializing_if="Option::is_none")]tolerance_bp:Option<u64>, steps:Vec<Step>,#[serde(default,skip_serializing_if="Sensitivity::standard")]sensitivity:Sensitivity});
record!(Step {
    drop_bp: u64,
    add_bp: u64
});
record!(Product {
    name: String,
    asset: String,
    #[serde(default,skip_serializing_if="Option::is_none")] unit: Option<u64>
});
record!(Data {date:String, source:String,cash:u64, markets:Vec<Market>, holdings:Vec<Holding>, #[serde(default,skip_serializing_if="Vec::is_empty")] positions:Vec<Position>});
record!(Market {
    asset: String,
    price: u64,
    date: String,
    source: String,
    ath: u64,
    ath_date: String,
    ath_source: String
});
record!(Peak {
    nav: u64,
    date: String,
    source: String
});
record!(Holding {
    product: String,
    quantity: u64,
    nav: u64,

    date: String,
    source: String
});
record!(Position {product:String,value:u64,#[serde(default,skip_serializing_if="Option::is_none")] quote: Option<Quote>});
record!(Quote {nav:u64,date:String,source:String,#[serde(default,skip_serializing_if="Option::is_none")] peak:Option<Peak>});
record!(Input {
    plan: Plan,
    #[serde(default = "Data::absent", skip_serializing_if = "Data::missing")]
    data: Data
});
record!(Report {total:u64, requested_bp:u64, funded_bp:u64, rows:Vec<Row>,#[serde(default,deserialize_with="tolerance::present",skip_serializing_if="Option::is_none")]rebalance:Option<Rebalance>});
record!(Row {asset:String,value:u64,current_bp:u64,base_bp:u64,target_bp:u64,target:u64,trade:i64,#[serde(default,deserialize_with="tolerance::present",skip_serializing_if="Option::is_none")]tolerance:Option<Tolerance>,drop_bp:u64,matched:Option<Step>,requested_bp:u64,#[serde(default,skip_serializing_if="Option::is_none")]target_pct_1e5:Option<u64>,#[serde(default,skip_serializing_if="Option::is_none")]cap_applied:Option<bool>,#[serde(default,skip_serializing_if="is_zero")]shortfall_yen:u64,#[serde(default,skip_serializing_if="Option::is_none")]yen_adjustment:Option<i64>});
pub const CASH: &str = "現金";
pub const FULL: u64 = 10000;
pub const MAX: u64 = 9_000_000_000_000_000;

pub fn today() -> Date {
    (OffsetDateTime::now_utc() + time::Duration::hours(9)).date()
}
fn parse(s: &str) -> Result<Date> {
    ensure!(
        s.len() == 10 && !s.starts_with("0000"),
        "日付は西暦1年以降の YYYY-MM-DD で入力してください"
    );
    Date::parse(s, format_description!("[year]-[month]-[day]"))
        .map_err(|_| anyhow::anyhow!("日付は実在する日を YYYY-MM-DD で入力してください"))
}
fn name_key(s: &str) -> String {
    icu_normalizer::ComposingNormalizer::new_nfkc()
        .normalize(s)
        .into_owned()
}
fn label(s: &str) -> Result<()> {
    use icu_properties::{CodePointMapData, props::GeneralCategory as Category};
    let categories = CodePointMapData::<Category>::new();
    ensure!(
        !s.is_empty()
            && s.trim() == s
            && !s.contains(['\u{2800}', '\u{fffc}'])
            && !s.chars().any(|c| matches!(
                categories.get(c),
                Category::Format
                    | Category::Control
                    | Category::PrivateUse
                    | Category::Unassigned
                    | Category::LineSeparator
                    | Category::ParagraphSeparator
            ))
            && s.chars().any(|c| !c.is_whitespace()
                && !matches!(
                    categories.get(c),
                    Category::NonspacingMark | Category::EnclosingMark | Category::SpacingMark
                ))
            && !s.chars().any(|c| icu_properties::CodePointSetData::new::<
                icu_properties::props::DefaultIgnorableCodePoint,
            >()
            .contains(c))
            && s.chars().count() <= 100,
        "名前・取得元は前後の空白や不可視の制御文字を含めず1〜100文字で入力してください"
    );
    Ok(())
}
fn source_label(s: &str) -> Result<()> {
    // Older records may contain text or emoji presentation selectors.
    let visible: String = s
        .chars()
        .filter(|c| !matches!(c,'\u{fe00}'..='\u{fe0f}'|'\u{e0100}'..='\u{e01ef}'))
        .collect();
    ensure!(s.chars().count() <= 100, "取得元は100文字以内です");
    label(&visible)
}
fn fresh(s: &str, source: &str, as_of: Date) -> Result<Date> {
    source_label(source)?;
    let d = parse(s)?;
    ensure!(
        (0..=7).contains(&(as_of - d).whole_days()),
        "日付が未来または8日以上前です。最新のデータを確認してください"
    );
    Ok(d)
}
// Largest remainders, with registration order as a stable tie breaker.
fn distribute(total: u64, weights: &[u64]) -> Vec<u64> {
    let sum = weights.iter().map(|&v| v as u128).sum::<u128>();
    if sum == 0 {
        return vec![0; weights.len()];
    }
    let amounts: Vec<_> = weights.iter().map(|&w| w as u128 * total as u128).collect();
    let mut result: Vec<_> = amounts.iter().map(|v| (v / sum) as u64).collect();
    let mut order: Vec<_> = (0..weights.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(amounts[i] % sum));
    for i in order
        .into_iter()
        .take((total - result.iter().sum::<u64>()) as usize)
    {
        result[i] += 1
    }
    result
}
impl Plan {
    fn has_fractional_power(&self) -> bool {
        self.assets
            .iter()
            .any(|a| matches!(a.sensitivity, Sensitivity::Half | Sensitivity::OneHalf))
    }
    pub fn version(&self) -> u32 {
        let original = self.original_version();
        if (4..=6).contains(&original) && self.has_fractional_power() {
            9
        } else if original == 4 && self.needs_bounds() {
            8
        } else {
            original
        }
    }
    fn original_version(&self) -> u32 {
        if self.has_tolerance() {
            7
        } else if self.schedule.is_some() {
            6
        } else if self.has_minimum() {
            5
        } else if self.strategy == Strategy::Weighted {
            4
        } else if self.assets.iter().any(|a| !a.sensitivity.standard()) {
            3
        } else {
            self.strategy.version()
        }
    }
}
impl Data {
    pub fn absent() -> Self {
        Self {
            cash: 0,
            date: String::new(),
            source: String::new(),
            markets: vec![],
            holdings: vec![],
            positions: vec![],
        }
    }
    pub fn missing(&self) -> bool {
        self == &Self::absent()
    }
}
impl Holding {
    pub fn valuation(&self, unit: u64) -> Result<u64> {
        ensure!(
            (1..=MAX).contains(&unit) && self.quantity <= MAX && (1..=MAX).contains(&self.nav),
            "口数・基準価額を確認してください"
        );
        let value = (u128::from(self.quantity) * u128::from(self.nav) + u128::from(unit) / 2)
            / u128::from(unit);
        ensure!(value <= MAX as u128, "総額が上限を超えています");
        Ok(value as u64)
    }
}
impl Input {
    pub fn calculate(&self, as_of: Date) -> Result<Report> {
        self.evaluate(as_of)?.with_context(|| {
            self.unavailable(as_of)
                .unwrap_or_else(|| "保有資産を確認してください".into())
        })
    }
    pub fn evaluate(&self, as_of: Date) -> Result<Option<Report>> {
        self.evaluate_shocked(as_of, &[])
    }
    fn evaluate_shocked(&self, as_of: Date, shocks: &[Shock]) -> Result<Option<Report>> {
        self.evaluate_version(as_of, shocks, self.plan.version())
    }
    fn evaluate_version(
        &self,
        as_of: Date,
        shocks: &[Shock],
        version: u32,
    ) -> Result<Option<Report>> {
        let Self { plan, data } = self;
        // Format 4 capped ratios before rounding, but did not cap whole yen.
        let bounds = matches!(version, 5..=9);
        let weighted = plan.strategy == Strategy::Weighted;
        let allocation_only = weighted && data.missing() && plan.products.is_empty();
        if !allocation_only {
            fresh(&data.date, &data.source, as_of).context("保有状況の日付・取得元")?;
        }
        ensure!(data.cash <= MAX, "現金が上限を超えています");
        if !plan.strategy.legacy() {
            ensure!(
                plan.funding.is_empty() && plan.assets.iter().all(|a| a.steps.is_empty()),
                "逆数配分に段階別ルール・原資は指定できません"
            );
        }
        let mut names = HashSet::new();
        let mut rows = Vec::new();
        ensure!(
            (2..=100).contains(&plan.assets.len()),
            "現金と少なくとも1つの資産を登録してください（最大100件）"
        );
        ensure!(
            plan.assets[0].name == CASH,
            "現金を資産の先頭に置いてください"
        );
        for (n, a) in plan.assets.iter().enumerate() {
            let number = if a.name == CASH {
                CASH.into()
            } else {
                format!("資産 {n}")
            };
            label(&a.name).with_context(|| format!("{number} の資産名"))?;
            ensure!(
                names.insert(name_key(&a.name)),
                "資産名が重複しています。{}",
                number
            );
            ensure!(
                a.base_bp <= a.cap_bp && a.cap_bp <= FULL,
                "{} の基本配分と上限を確認してください",
                number
            );
            ensure!(
                a.minimum_yen <= MAX && (weighted || a.minimum_yen == 0),
                "{number} の最低保有額を確認してください（商品別方式のみ、最大{MAX}円）"
            );
            ensure!(
                a.tolerance_bp.is_none_or(|v| weighted && v <= FULL),
                "{number} の許容幅は商品別方式で0〜100ポイントです"
            );
            let cash = a.name == CASH;
            ensure!(
                (!cash && !plan.strategy.legacy()) || a.sensitivity.standard(),
                "現金と旧方式には感応度を設定できません"
            );
            ensure!(
                !(cash || a.name == plan.funding) || a.steps.is_empty(),
                "現金と原資には上乗せを設定できません"
            );
            let drop_bp = if cash {
                ensure!(a.index.is_empty(), "現金の指数は空欄です");
                0
            } else if weighted {
                ensure!(
                    a.index.is_empty(),
                    "商品別方式では資産の指数は指定できません"
                );
                0
            } else {
                label(&a.index).with_context(|| format!("{number} の指数名"))?;
                let m = data
                    .markets
                    .iter()
                    .find(|m| m.asset == a.name)
                    .with_context(|| format!("{} の市場データが必要です", number))?;
                let d = fresh(&m.date, &m.source, as_of)
                    .with_context(|| format!("{number} の現在値の日付・取得元"))?;
                source_label(&m.ath_source)
                    .with_context(|| format!("{number} の最高値の取得元"))?;
                ensure!(
                    m.price > 0
                        && m.price <= m.ath
                        && m.ath <= MAX
                        && parse(&m.ath_date)
                            .with_context(|| format!("{number} の最高値の日付"))?
                            <= d
                        && (m.ath_date != m.date || m.price == m.ath),
                    "{} の現在値・最高値・最高値の日付を確認してください。高値更新時は最高値も更新してください",
                    number
                );
                (((m.ath - m.price) as u128 * FULL as u128) / m.ath as u128) as u64
            };
            let mut prev = (0, 0);
            let mut matched = None;
            for s in &a.steps {
                ensure!(
                    (prev.0 + 1..FULL).contains(&s.drop_bp)
                        && (prev.1 + 1..=FULL).contains(&s.add_bp),
                    "{} の下落率と上乗せは正の値を小さい順に設定してください（下落率は100%未満）",
                    number
                );
                prev = (s.drop_bp, s.add_bp);
                if drop_bp >= s.drop_bp {
                    matched = Some(s.clone())
                }
            }
            let requested_bp = matched
                .as_ref()
                .map_or(0, |s| s.add_bp.min(a.cap_bp - a.base_bp));
            rows.push(Row {
                asset: a.name.clone(),
                value: if cash { data.cash } else { 0 },
                current_bp: 0,
                base_bp: a.base_bp,
                target_bp: a.base_bp,
                target: 0,
                target_pct_1e5: None,
                cap_applied: None,
                shortfall_yen: 0,
                yen_adjustment: None,
                trade: 0,
                tolerance: None,
                drop_bp,
                matched,
                requested_bp,
            });
        }
        ensure!(
            if weighted {
                data.markets.is_empty()
            } else {
                data.markets.len() + 1 == rows.len()
            },
            "現金と各資産の市場データを過不足なく登録してください"
        );
        plan.validate_schedule()?;
        if allocation_only {
            return Ok(None);
        }
        let mut products = HashSet::new();
        ensure!(
            (if weighted {
                data.holdings.is_empty() && plan.products.len() == data.positions.len()
            } else {
                data.positions.is_empty() && plan.products.len() == data.holdings.len()
            }) && plan.products.len() <= 1000,
            "商品と保有データの件数を確認してください（最大1000件）"
        );
        let mut total = data.cash;
        for (n, p) in plan.products.iter().enumerate() {
            let number = format!("商品 {}", n + 1);
            label(&p.name).with_context(|| format!("{number} の商品名"))?;
            ensure!(
                products.insert(name_key(&p.name))
                    && p.asset != CASH
                    && if weighted {
                        p.unit.is_none()
                    } else {
                        p.unit.is_some_and(|u| (1..=MAX).contains(&u))
                    },
                "{} の重複、所属資産、単位を確認してください",
                number
            );
            let value = if weighted {
                let pos = data
                    .positions
                    .iter()
                    .find(|h| h.product == p.name)
                    .with_context(|| format!("{number} の評価額が必要です"))?;
                if let Some(h) = &pos.quote {
                    source_label(&h.source)
                        .with_context(|| format!("{number} の現在値の取得元"))?;
                    let day = parse(&h.date)?;
                    ensure!(
                        day <= as_of && (1..=MAX).contains(&h.nav),
                        "{number} の現在値・日付を確認してください"
                    );
                    if let Some(peak) = &h.peak {
                        source_label(&peak.source)
                            .with_context(|| format!("{number} の最高値の取得元"))?;
                        let d = parse(&peak.date)?;
                        ensure!(
                            (h.nav..=MAX).contains(&peak.nav)
                                && d <= day
                                && (day > d || peak.nav == h.nav),
                            "{number} の現在値・最高値と日付を確認してください"
                        );
                    }
                }
                pos.value
            } else {
                let h = data
                    .holdings
                    .iter()
                    .find(|h| h.product == p.name)
                    .with_context(|| format!("{} の保有データが必要です", number))?;
                fresh(&h.date, &h.source, as_of)
                    .with_context(|| format!("{number} の基準価額の日付・取得元"))?;
                ensure!(
                    (1..=MAX).contains(&h.nav) && h.quantity <= MAX,
                    "{} の基準価額・数量を確認してください",
                    number
                );
                h.valuation(p.unit.unwrap())?
            };
            ensure!(value <= MAX - total, "総額が上限を超えています");
            rows.iter_mut()
                .find(|r| r.asset == p.asset)
                .context("商品の所属資産が未登録です")?
                .value += value;
            total += value;
        }
        for (row, base) in rows.iter_mut().zip(plan.base_bps(total)) {
            row.base_bp = base;
            row.target_bp = row.base_bp;
        }
        if weighted && self.unavailable_with_bounds(as_of, bounds).is_some() {
            return Ok(None);
        }
        ensure!(
            total > 0,
            "総資産額が0円です。数量または現金を入力してください"
        );
        let mut rebalance = None;
        let (requested_bp, funded_bp, targets) = if !plan.strategy.legacy() {
            let (weights, targets) = if bounds {
                let (weights, targets, decision) =
                    bounds::allocate(self, &mut rows, total, shocks, matches!(version, 7 | 9))?;
                rebalance = decision;
                (weights, targets)
            } else {
                let weights = if weighted {
                    inverse::weighted(self, &mut rows, shocks)?
                } else {
                    inverse::weights(self, &mut rows)
                };
                let targets = inverse::shares(total, &weights);
                (weights, targets)
            };
            for ((row, bp), pct) in rows
                .iter_mut()
                .zip(inverse::shares(FULL, &weights))
                .zip(inverse::shares(10_000_000, &weights))
            {
                row.target_bp = bp;
                row.target_pct_1e5 = Some(pct);
            }
            (0, 0, targets)
        } else {
            let fund = rows
                .iter()
                .position(|r| r.asset == plan.funding)
                .context("原資に登録済みの資産名を指定してください")?;
            let requests: Vec<_> = rows.iter().map(|r| r.requested_bp).collect();
            let requested_bp = requests.iter().sum::<u64>();
            let funded_bp = requested_bp.min(rows[fund].base_bp);
            rows[fund].target_bp -= funded_bp;
            for (r, extra) in rows.iter_mut().zip(distribute(funded_bp, &requests)) {
                r.target_bp += extra
            }
            let targets = distribute(total, &rows.iter().map(|r| r.target_bp).collect::<Vec<_>>());
            (requested_bp, funded_bp, targets)
        };
        let current = distribute(FULL, &rows.iter().map(|r| r.value).collect::<Vec<_>>());
        for (((r, target), ratio), a) in rows.iter_mut().zip(targets).zip(current).zip(&plan.assets)
        {
            r.shortfall_yen = a.minimum_yen.saturating_sub(r.value);
            r.current_bp = ratio;
            r.target = target;
            r.trade = if rebalance == Some(Rebalance::Within) {
                0
            } else {
                target as i64 - r.value as i64
            };
        }
        Ok(Some(Report {
            rebalance,
            total,
            requested_bp,
            funded_bp,
            rows,
        }))
    }
}
#[cfg(test)]
include!("../tests/support/fixtures.rs");
mod backfill;
mod contribution;
pub use backfill::*;
mod history;
pub use history::*;
