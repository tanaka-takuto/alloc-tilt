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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub review: Vec<FieldReview>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub daily_totals: BTreeMap<String, Option<u64>>,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldAction {
    Include,
    Exclude,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct FieldChoice {
    pub id: String,
    pub action: FieldAction,
}

#[derive(Debug, Serialize)]
pub struct FieldValue {
    pub row: usize,
    pub date: String,
    pub yen: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct FieldReview {
    pub id: String,
    pub column: Option<usize>,
    pub asset: String,
    pub product: Option<String>,
    pub values: Vec<FieldValue>,
    pub action: Option<FieldAction>,
}

impl Backfill {
    pub fn choices(&self) -> Vec<FieldChoice> {
        self.review
            .iter()
            .filter_map(|field| {
                Some(FieldChoice {
                    id: field.id.clone(),
                    action: field.action?,
                })
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Detail,
    Ambiguous,
    Aggregate,
}

// Never infer a fund or an account from the spelling of a possible total.
// Only unambiguous summary headings are blocked outright. Everything else
// containing an aggregate marker needs a decision for that column or row.
fn kind(label: &str) -> Kind {
    let key: String = label
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let base = ["jpy", "usd", "yen", "円"]
        .iter()
        .find_map(|unit| key.strip_suffix(unit))
        .unwrap_or(&key);
    if matches!(
        base,
        "合計"
            | "総合計"
            | "総額"
            | "総資産"
            | "総資産額"
            | "資産合計"
            | "評価額合計"
            | "小計"
            | "総計"
            | "計"
            | "総評価額"
            | "資産総額"
            | "総残高"
            | "資産計"
            | "件数"
            | "社数"
            | "口座数"
            | "銘柄数"
            | "total"
            | "subtotal"
            | "grandtotal"
            | "totalassets"
            | "totalvalue"
            | "portfoliototal"
            | "assetstotal"
    ) || [
        "合計",
        "小計",
        "総計",
        "合算",
        "集計",
        "総評価額",
        "総資産",
        "総残高",
        "保有資産時価総額",
        "grandtotal",
        "subtotal",
    ]
    .iter()
    .any(|word| key.contains(word))
        && !key.contains("計画")
    {
        return Kind::Aggregate;
    }
    if [
        "total",
        "portfoliovalue",
        "合算",
        "計",
        "総額",
        "総資産",
        "総評価額",
        "総時価",
        "総残高",
        "総保有額",
        "総金額",
        "件数",
        "社数",
        "口座数",
        "銘柄数",
        "全保有分",
        "全保有額",
        "全口座分",
        "全銘柄分",
    ]
    .iter()
    .any(|term| key.contains(term))
    {
        Kind::Ambiguous
    } else {
        Kind::Detail
    }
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
    preview_csv_with_choices(csv, history, batches, &[])
}

pub fn preview_csv_with_choices(
    csv: &str,
    history: &[Entry],
    batches: &[Batch],
    choices: &[FieldChoice],
) -> Result<Backfill> {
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
        review: vec![],
        daily_totals: BTreeMap::new(),
    };
    let mut decisions = HashMap::new();
    for choice in choices {
        ensure!(
            decisions
                .insert(choice.id.as_str(), choice.action)
                .is_none(),
            "同じ欄を複数回指定しています"
        );
    }
    let mut input_id = None;
    let mut columns_to_review: HashMap<usize, usize> = HashMap::new();
    let mut excluded = HashSet::new();
    let mut included = HashSet::new();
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
                let (known, asset_kind) = names
                    .entry(key.clone())
                    .or_insert_with(|| (asset.clone(), kind(&key)));
                ensure!(
                    known == asset,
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
                let product_kind = product
                    .as_deref()
                    .map(|p| kind(&name_key(p)))
                    .unwrap_or(Kind::Detail);
                let kinds = [*asset_kind, product_kind];
                ensure!(
                    !kinds.contains(&Kind::Aggregate),
                    "合計欄を除いてください（{asset}）"
                );
                if kinds.contains(&Kind::Ambiguous) {
                    let row = i + 2;
                    let column = (!long).then_some(j + 1);
                    let index = if !long && let Some(&index) = columns_to_review.get(&j) {
                        index
                    } else {
                        if input_id.is_none() {
                            input_id = Some(fingerprint(&csv)?);
                        }
                        let position =
                            column.map_or_else(|| format!("row-{row}"), |c| format!("column-{c}"));
                        let id = format!("{position}-{}", input_id.as_deref().unwrap());
                        let action = decisions.remove(id.as_str());
                        let index = result.review.len();
                        result.review.push(FieldReview {
                            id,
                            column,
                            asset: asset.clone(),
                            product: product.clone(),
                            values: vec![],
                            action,
                        });
                        if !long {
                            result.columns[j].push_str(match action {
                                Some(FieldAction::Exclude) => "（集計として除外）",
                                Some(FieldAction::Include) => "（明細として取り込み）",
                                None => "（未選択）",
                            });
                            columns_to_review.insert(j, index);
                        }
                        index
                    };
                    let field = &mut result.review[index];
                    field.values.push(FieldValue {
                        row,
                        date: day.clone(),
                        yen,
                    });
                    if field.action != Some(FieldAction::Include) {
                        if long {
                            excluded.insert((day.clone(), asset.clone()));
                        }
                        continue;
                    }
                }
                if included.insert(asset.clone()) {
                    assets.push(asset.clone());
                }
                values.push(Valuation {
                    asset: asset.clone(),
                    product,
                    yen,
                });
            }
            if !values.is_empty() {
                days.entry(day).or_default().extend(values);
            }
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
    ensure!(
        decisions.is_empty(),
        "選択とCSVが一致しません。元のCSVを再確認してください"
    );
    let pending = result
        .review
        .iter()
        .filter(|field| field.action.is_none())
        .count();
    if pending > 0 {
        result.errors.push(format!("{pending}件が未選択です。各欄を集計として除外するか明細として取り込むか選択してください"));
        return Ok(result);
    }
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
                if !present.contains(asset) && !excluded.contains(&(date.clone(), asset.clone())) {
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
        if !result.review.is_empty() {
            result.daily_totals.insert(day.date.clone(), day.total());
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
