use super::*;
use std::collections::{BTreeMap, HashMap};

record!(Valuation {asset:String,product:Option<String>,yen:Option<u64>});
record!(Day {date:String, values:Vec<Valuation>});
record!(Batch {version:u32,previous:String,saved_at:i64,days:Vec<Day>});

impl Day {
    pub fn total(&self) -> Option<u64> {
        self.values
            .iter()
            .try_fold(0u64, |sum, v| sum.checked_add(v.yen?))
    }
    pub(crate) fn validate(&self) -> Result<()> {
        parse(&self.date)?;
        let mut assets = HashSet::new();
        let mut total = 0;
        let mut known = false;
        for v in &self.values {
            label(&v.asset)?;
            if let Some(p) = &v.product {
                label(p)?;
            }
            ensure!(assets.insert(name_key(&v.asset)), "資産が重複しています");
            if let Some(n) = v.yen {
                ensure!(n <= MAX - total, "評価額の合計が上限を超えています");
                total += n;
                known = true;
            }
        }
        ensure!(known, "評価額を1つ以上入力してください");
        Ok(())
    }
}
pub(crate) fn fingerprint(value: &impl Serialize) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(Sha256::digest(serde_json::to_vec(value)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .concat())
}
impl Batch {
    pub(crate) fn digest(&self) -> Result<String> {
        fingerprint(self)
    }
}
#[derive(Debug, Serialize)]
pub struct Backfill {
    pub columns: Vec<String>,
    pub days: Vec<Day>,
    pub errors: Vec<String>,
    pub confirmation: Option<String>,
}

fn date(text: &str) -> Result<String> {
    let mut parts = text.split(if text.contains('/') { '/' } else { '-' });
    let [y, m, d] = std::array::from_fn(|_| parts.next().unwrap_or(""));
    ensure!(
        parts.next().is_none()
            && y.len() == 4
            && (1..=2).contains(&m.len())
            && (1..=2).contains(&d.len())
            && text
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == '/'),
        "日付は YYYY-MM-DD または YYYY/M/D です"
    );
    let date = parse(&format!("{y}-{m:0>2}-{d:0>2}"))?;
    ensure!(date < today(), "過去の日付を指定してください");
    Ok(date.to_string())
}
fn aggregate(asset: &str) -> bool {
    // NFKC has already folded full-width text. Keep word boundaries for
    // annotations and also check the joined spelling (合 計, Total Assets).
    let lower = asset
        .to_ascii_lowercase()
        .replace("u.s.", "us")
        .replace("u.s ", "us ");
    // Never let an annotation change the meaning of its preceding label.
    // Spaces, hyphens and underscores can also separate words in fund names.
    let fragments = lower
        .split(|c: char| !c.is_alphanumeric() && !c.is_whitespace() && !matches!(c, '_' | '-'));
    for part in fragments
        .filter(|s| !s.is_empty() && s.len() != lower.len())
        .chain(std::iter::once(lower.as_str()))
    {
        // Disambiguate 計画 before removing spaces: 資産計 画面表示用
        // contains a total, whereas 資産計画ファンド is a fund name.
        let compact: String = part
            .replace("計画面", "計 画面")
            .replace("総合計画", " ")
            .replace("資産計画", "資産")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        if aggregate_word(&compact, part.len() == lower.len()) {
            return true;
        }
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "計")
}

// Require a complete index descriptor. A prefix alone cannot distinguish
// 比 from 比較用, or 別 from 別口座含む.
fn market_cap_descriptor(text: &str) -> bool {
    let mut text = text;
    for suffix in [
        "ファンド",
        "投信",
        "etf",
        "インデックス",
        "連動型",
        "連動",
        "指数",
        "型",
        "方式",
    ] {
        text = text
            .strip_suffix(suffix)
            .filter(|s| !s.is_empty())
            .unwrap_or(text);
    }
    if let Some(rank) = text
        .strip_prefix("上位")
        .or_else(|| text.strip_prefix("下位"))
    {
        return matches!(
            rank.trim_start_matches(|c: char| c.is_ascii_digit()),
            "" | "社" | "銘柄" | "社株"
        );
    }
    matches!(
        text,
        "加重"
            | "加重平均"
            | "別"
            | "順"
            | "比"
            | "比率"
            | "比例"
            | "連動"
            | "ウェイト"
            | "ウエイト"
            | "ランキング"
            | "指数"
            | "重み"
            | "重み付け"
            | "規模"
            | "方式"
    )
}

fn aggregate_word(name: &str, whole_label: bool) -> bool {
    // A market-cap index may specify its weighting or rank in parentheses.
    // Inspect that qualifier together with the label, not in isolation.
    if whole_label
        && name.match_indices("総額").any(|(i, term)| {
            let after = &name[i + term.len()..];
            !name[..i].ends_with("時価") || !market_cap_descriptor(after)
        })
    {
        return true;
    }
    if [
        "合計",
        "総計",
        "小計",
        "総資産",
        "総評価額",
        "総時価",
        "総残高",
        "総保有額",
        "総金額",
        "集計",
        "資産計",
        "資産額計",
        "評価額計",
        "残高計",
        "金額計",
        "grandtotal",
        "subtotal",
        "portfoliovalue",
    ]
    .iter()
    .any(|term| name.contains(term))
    {
        return true;
    }
    if name.starts_with('計')
        && !name.starts_with("計量")
        && (!name.starts_with("計画") || name.starts_with("計画面"))
        || ["円計", "jpy計", "usd計", "yen計"]
            .iter()
            .any(|unit| name.contains(unit))
    {
        return true;
    }
    // Detect a total before or after currency and portfolio qualifiers.
    // Keep established fund terms together, checking every occurrence
    // so that even "Total Return – Total" is still an aggregate.
    name.match_indices("total").any(|(i, term)| {
        let after = &name[i + term.len()..];
        if ["value", "balance", "amount", "assets", "holdings"]
            .iter()
            .any(|unit| after.contains(unit))
        {
            return true;
        }
        ![
            "return",
            "stockmarket",
            "bondmarket",
            "marketindex",
            "marketetf",
            "usstock",
            "usbond",
            "usmarket",
            "international",
            "worldstock",
            "worldbond",
            "worldmarket",
            "energies",
        ]
        .iter()
        .any(|s| after.starts_with(s))
    })
}
fn amount(text: &str) -> Result<Option<u64>> {
    if text.is_empty() {
        return Ok(None);
    }
    let text = text.strip_prefix(['¥', '￥']).unwrap_or(text);
    let text = text.strip_suffix('円').unwrap_or(text);
    for (i, part) in text.split(',').enumerate() {
        ensure!(
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && (!text.contains(',')
                    || if i == 0 {
                        part.len() <= 3
                    } else {
                        part.len() == 3
                    }),
            "評価額は0以上の整数（円）です"
        );
    }
    Ok(Some(
        text.replace(',', "")
            .parse()
            .context("金額が大きすぎます")?,
    ))
}

// Labels cannot contain line breaks. Reject malformed quoting instead of
// allowing a stray quote to swallow subsequent records.
fn fields(mut line: &str) -> Result<Vec<String>> {
    let mut cells = vec![];
    loop {
        let value = if let Some(mut rest) = line.strip_prefix('"') {
            let mut value = String::new();
            loop {
                let (part, tail) = rest.split_once('"').context("引用符が閉じていません")?;
                value.push_str(part);
                if let Some(next) = tail.strip_prefix('"') {
                    value.push('"');
                    rest = next;
                } else {
                    line = tail;
                    break;
                }
            }
            value
        } else {
            let n = line.find(',').unwrap_or(line.len());
            let (value, tail) = line.split_at(n);
            ensure!(!value.contains('"'), "引用符の位置が不正です");
            line = tail;
            value.to_owned()
        };
        ensure!(cells.len() < 257, "資産は1日256件までです");
        cells.push(value.trim().to_owned());
        if line.is_empty() {
            return Ok(cells);
        }
        line = line
            .strip_prefix(',')
            .context("引用符の後に余分な文字があります")?;
    }
}

pub fn preview_csv(csv: &str, history: &[Entry], batches: &[Batch]) -> Result<Backfill> {
    ensure!(
        csv.len() <= 4 * 1024 * 1024,
        "CSVは4 MiB以内に分けてください"
    );
    let mut lines = csv.trim_start_matches('\u{feff}').lines();
    let header = fields(lines.next().context("見出しがありません")?)?;
    ensure!(
        header.len() >= 2
            && matches!(
                header[0].to_ascii_lowercase().as_str(),
                "日付" | "評価日" | "date"
            ),
        "先頭列を「日付」、続く列を資産名にしてください"
    );
    let long = matches!(
        header[1].to_ascii_lowercase().as_str(),
        "資産名" | "資産" | "asset"
    );
    let mut columns = vec!["1列目 → 評価日".to_owned()];
    if long {
        ensure!(
            matches!(header.len(), 3 | 4)
                && matches!(
                    header[2].to_ascii_lowercase().as_str(),
                    "評価額" | "金額" | "yen" | "amount" | "value"
                )
                && (header.len() == 3
                    || matches!(
                        header[3].to_ascii_lowercase().as_str(),
                        "商品名" | "product"
                    )),
            "縦形式は 日付,資産名,評価額,商品名（任意）の順です"
        );
        columns.extend(["2列目 → 資産名".into(), "3列目 → 評価額".into()]);
        if header.len() == 4 {
            columns.push("4列目 → 商品名".into());
        }
    } else {
        let mut seen = HashSet::new();
        for (i, h) in header.iter().enumerate().skip(1) {
            label(h)?;
            ensure!(
                !matches!(
                    name_key(h).to_ascii_lowercase().as_str(),
                    "日付" | "評価日" | "date"
                ),
                "{}列目の評価日が重複しています",
                i + 1
            );
            ensure!(seen.insert(name_key(h)), "列が重複しています（{h}）");
            columns.push(format!("{}列目 → {h}", i + 1));
        }
    }
    let mut result = Backfill {
        columns,
        days: vec![],
        errors: vec![],
        confirmation: None,
    };
    let mut days: BTreeMap<String, Vec<Valuation>> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut names = HashMap::new();
    let mut assets = vec![];
    let mut size = 0usize;
    let mut invalid_dates = HashSet::new();
    let mut occupied = HashSet::new();
    for e in history {
        let s = &e.snapshot;
        if !s.input.data.missing() {
            occupied.insert(evaluation_day(s));
        }
    }
    occupied.extend(
        batches
            .iter()
            .flat_map(|b| b.days.iter().map(|d| d.date.as_str())),
    );
    for (i, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        size += if long { 1 } else { header.len() - 1 };
        ensure!(size <= 100_000, "評価額は10万件以内に分けてください");
        let mut row_date = None;
        let row = (|| -> Result<()> {
            let cells = fields(line)?;
            let day = date(&cells[0])?;
            row_date = Some(day.clone());
            ensure!(cells.len() == header.len(), "列数が見出しと一致しません");
            if occupied.contains(day.as_str()) {
                result
                    .errors
                    .push(format!("{}行目　{day} は保存済みです", i + 2));
            }
            let mut values = vec![];
            for j in 1..if long { 2 } else { cells.len() } {
                let asset = if long { &cells[1] } else { &header[j] };
                label(asset)?;
                let key = name_key(asset);
                ensure!(
                    seen.insert((day.clone(), key.clone())),
                    "{day} の {asset} が重複しています"
                );
                if !names.contains_key(&key) {
                    ensure!(!aggregate(&key), "合計欄を除いてください（{asset}）");
                    assets.push(asset.clone());
                }
                ensure!(
                    names.entry(key).or_insert_with(|| asset.clone()) == asset,
                    "同じ資産の表記を統一してください（{asset}）"
                );
                let product = if long {
                    cells.get(3).filter(|p| !p.is_empty()).cloned()
                } else {
                    None
                };
                if let Some(p) = &product {
                    label(p)?;
                }
                let yen = amount(&cells[if long { 2 } else { j }])
                    .with_context(|| format!("{asset} の金額を確認してください"))?;
                values.push(Valuation {
                    asset: asset.clone(),
                    product,
                    yen,
                });
            }
            days.entry(day).or_default().extend(values);
            Ok(())
        })();
        if let Err(e) = row {
            if let Some(d) = row_date {
                invalid_dates.insert(d);
            }
            result.errors.push(format!("{}行目　{e:#}", i + 2));
        }
    }
    ensure!(
        assets.len() <= 256 && assets.len() * days.len() <= 100_000,
        "資産は256件、日数×資産数は10万件以内に分けてください"
    );
    for (date, mut values) in days {
        if invalid_dates.contains(&date) {
            continue;
        }
        if long {
            let present = values
                .iter()
                .map(|v| v.asset.clone())
                .collect::<HashSet<_>>();
            for asset in &assets {
                if !present.contains(asset) {
                    values.push(Valuation {
                        asset: asset.clone(),
                        product: None,
                        yen: None,
                    });
                }
            }
        }
        let day = Day { date, values };
        if let Err(e) = day.validate() {
            result.errors.push(format!("{}　{e}", day.date));
            continue;
        }
        result.days.push(day);
    }
    if result.days.is_empty() && result.errors.is_empty() {
        result.errors.push("評価額の行がありません".into());
    }
    Ok(result)
}

pub fn evaluation_day(s: &Snapshot) -> &str {
    if s.input.data.missing() {
        &s.as_of
    } else {
        &s.input.data.date
    }
}
