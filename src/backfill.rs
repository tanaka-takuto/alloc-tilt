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
    // Keep annotation boundaries so an account or currency label cannot
    // become part of an index name. Check joined terms too (合・計).
    let mut name = String::new();
    let mut ends = Vec::new();
    let mut parts = Vec::new();
    let mut outside_end = 0;
    let mut depth = 0usize;
    let open = ['(', '[', '【', '「', '《'];
    let close = [')', ']', '】', '」', '》'];
    for part in lower.split_inclusive(|c| open.contains(&c) || close.contains(&c)) {
        let start = name.len();
        name.extend(
            part.replace("計画面", "計 画面")
                .replace("総合計画", " ")
                .replace("資産計画", "資産")
                .chars()
                .filter(|c| c.is_alphanumeric()),
        );
        if name.len() > start {
            if is_sum_label(&name[start..]) {
                return true;
            }
            ends.push(name.len());
            parts.push(part.trim_end_matches(|c| open.contains(&c) || close.contains(&c)));
            if depth == 0 {
                outside_end = name.len();
            }
        }
        if part.ends_with(open) {
            depth += 1;
        } else if part.ends_with(close) {
            depth = depth.saturating_sub(1);
        }
    }
    let qualifier = |offset: usize| {
        let end = ends
            .iter()
            .copied()
            .find(|&end| end > offset)
            .unwrap_or(name.len());
        &name[offset..end]
    };
    is_sum_label(&name)
        || lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with('計') && sum_marker(word))
        || name.match_indices("総額").any(|(i, term)| {
            !name[..i].ends_with("時価") || !market_cap_descriptor(qualifier(i + term.len()))
        })
        || name.match_indices("total").any(|(i, term)| {
            let offset = i + term.len();
            let descriptor = qualifier(offset);
            let descriptor_end = offset + descriptor.len();
            let notes = &name[descriptor_end..];
            let tail = lower
                .split_once("total")
                .map_or(&lower[..], |(_, tail)| tail);
            ends.contains(&offset)
                || !fund_descriptor(descriptor)
                // A note can follow a fund, but cannot hide another
                // component of a sum, as in "Stock (JPY) + Bonds".
                || outside_end > descriptor_end
                || sum_expression(tail)
                || lists_components(notes, &parts[ends.partition_point(|&end| end <= descriptor_end)..])
                || ends.iter().copied().filter(|&end| end > descriptor_end)
                    .scan(descriptor_end, |start, end| {
                        let note = &name[*start..end];
                        *start = end;
                        Some(note)
                    })
                    .any(|note| aggregate_note(descriptor, note))
                || [
                    "valuation",
                    "value",
                    "balance",
                    "amount",
                    "assets",
                    "holdings",
                    "cash",
                ]
                .iter()
                .any(|word| notes.contains(word))
        })
}

// Match one complete identifier. The same rule applies to Japanese and
// English accounts. Never concatenate IDs, counts or years across notes.
fn lists_components(notes: &str, parts: &[&str]) -> bool {
    // Account types and institution names can share one trailing 口座.
    // Count each category separately: a fund can have one broker and one type.
    for group in [
        &["nisa", "ideco", "一般", "特定"][..],
        &["証券", "銀行"],
        &["源泉徴収"],
        &["fund"],
        &["配当"],
        &["年"],
    ] {
        if group
            .iter()
            .map(|term| notes.matches(term).count())
            .sum::<usize>()
            > 1
        {
            return true;
        }
    }
    // Preserve boundaries: SPY and 口座SP1 are not index names, nor
    // is 円山銀行 a currency. 円換算 describes display units.
    let currencies = ["jpy", "usd", "eur", "ドル", "ユーロ"]
        .iter()
        .map(|unit| notes.matches(unit).count())
        .sum::<usize>()
        + parts
            .iter()
            .flat_map(|p| p.split(['・', '/', '、', ',', '|', ';']))
            .filter(|p| !p.contains("銀行") && !p.contains("証券"))
            .map(|p| p.matches('円').count() - p.matches("円換算").count())
            .sum::<usize>();
    let indices = ["s&p", "nasdaq", "topix", "日経", "msci"]
        .iter()
        .map(|term| parts.iter().map(|p| p.matches(term).count()).sum::<usize>())
        .sum::<usize>();
    if currencies > 1 || indices > 1 {
        return true;
    }
    if notes.contains("源泉徴収")
        && ((notes.contains("あり") || notes.contains('有'))
            && (notes.contains("なし") || notes.contains('無')))
    {
        return true;
    }
    let units = ["口座", "account", "銘柄"];
    let count: usize = units.iter().map(|u| notes.matches(u).count()).sum();
    if count == 0 {
        return ["社", "件"].iter().any(|u| notes.contains(u))
            && (notes.contains(|c: char| c.is_ascii_digit())
                || notes.contains([
                    '全', '両', '各', '二', '三', '四', '五', '六', '七', '八', '九', '十', '百',
                    '千',
                ])
                || notes.contains("複数"));
    }
    if count > 1 {
        return true;
    }
    let mut found = false;
    for raw in parts.iter().flat_map(|part| part.split('・')) {
        let part = raw.trim();
        let Some((prefix, id)) = units.iter().find_map(|u| part.split_once(u)) else {
            if !account_metadata(part) {
                return true;
            }
            continue;
        };
        found = true;
        let owner = prefix.trim();
        let owner_ok = matches!(
            owner,
            "" | "証券"
                | "銀行"
                | "特定"
                | "一般"
                | "nisa"
                | "新nisa"
                | "旧nisa"
                | "つみたてnisa"
                | "積立nisa"
                | "保有"
                | "ideco"
        ) || (["証券", "銀行"].iter().any(|s| owner.ends_with(s))
            && !owner.contains(['全', '各', '両'])
            && ![
                "複数",
                "つの",
                "社の",
                "各社",
                "すべて",
                "全て",
                "社分",
                "か所",
                "行の",
                "行分",
                "社保有",
                "行保有",
                "および",
                "及び",
                "ならびに",
                "並びに",
                "夫婦",
                "家族分",
                "親子",
                "まとめ",
                "共同",
            ]
            .iter()
            .any(|s| owner.contains(s))
            && owner.chars().all(char::is_alphabetic)
            && !institution_count(owner.trim_end_matches("証券").trim_end_matches("銀行")));
        if !owner_ok || !single_identifier(id.trim()) {
            return true;
        }
    }
    !found
}

fn institution_count(name: &str) -> bool {
    // A kana name (ひとみ銀行) can contain と without listing owners.
    if name
        .trim_end_matches('と')
        .split_once('と')
        .is_some_and(|_| {
            name.ends_with('の')
                || !name.chars().all(|c| ('ぁ'..='ゖ').contains(&c))
                || name.contains("あわせ")
        })
    {
        return true;
    }
    // A numeral can be part of the name (三葉銀行), or a count (三大銀行).
    name.match_indices([
        '二', '三', '四', '五', '六', '七', '八', '九', '十', '百', '千',
    ])
    .any(|(at, numeral)| {
        let rest = &name[at + numeral.len()..];
        rest.is_empty() || rest.starts_with(['大', '行', '社', 'つ', '個', 'か', '箇', '口'])
    })
}

// An ambiguous Total label can name a real fund or list other columns.
// Resolve those references once per CSV. A coincidental 50% holding alone
// is not evidence of a subtotal. Do not apply this rule to saved history.
struct ComponentGroup<'a> {
    asset: &'a str,
    members: Vec<&'a str>,
    ambiguous: bool,
}

fn named_components(assets: &[String]) -> Vec<ComponentGroup<'_>> {
    let keys: Vec<_> = assets
        .iter()
        .map(|s| name_key(s).to_ascii_lowercase())
        .collect();
    if !keys.iter().any(|key| key.contains("total")) {
        return vec![];
    }
    let mut groups = vec![];
    let mut aliases = BTreeMap::new();
    for (j, key) in keys.iter().enumerate() {
        let base = key
            .split(['(', '[', '【', '「', '《'])
            .next()
            .unwrap_or_default()
            .trim();
        let bare = base
            .rsplit_once(['・', '/', ' '])
            .filter(|(_, ty)| account_metadata(ty.trim()) || ty.trim().ends_with("口座"))
            .map_or(base, |(name, _)| name.trim());
        let owner = bare
            .rsplit_once("口座")
            .filter(|(_, id)| single_identifier(id.trim()))
            .map_or(bare, |(owner, _)| owner.trim());
        let stem = owner.trim_end_matches("銀行").trim_end_matches("証券");
        for alias in [key.as_str(), base, bare, owner, stem] {
            if !alias.is_empty() {
                aliases.entry(alias).or_insert_with(Vec::new).push(j);
            }
        }
    }
    // Keep every account for an abbreviation, regardless of column order.
    let mut aliases = aliases.into_iter().collect::<Vec<_>>();
    for (_, accounts) in &mut aliases {
        accounts.dedup();
    }
    aliases.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));

    for (i, key) in keys.iter().enumerate() {
        let Some((_, tail)) = key.split_once("total") else {
            continue;
        };
        let Some((descriptor, note)) = tail.split_once(['(', '[', '【', '「', '《']) else {
            continue;
        };
        let asset = assets[i].as_str();
        // A generic heading can refer to all accounts without giving the
        // individual column names. Do not infer this for a named ETF.
        let normalized: String = descriptor.chars().filter(|c| c.is_alphanumeric()).collect();
        if assets.len() >= 3
            && (normalized.ends_with("stock") || normalized.ends_with("bond"))
            && note.split_once('と').is_some_and(|(a, b)| {
                a.chars().count() >= 2
                    && ["証券口座", "銀行口座"].iter().any(|suffix| {
                        b.split_once(suffix)
                            .is_some_and(|(name, _)| name.chars().count() >= 2)
                    })
            })
        {
            groups.push(ComponentGroup {
                asset,
                ambiguous: false,
                members: assets
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, s)| s.as_str())
                    .collect(),
            });
        }
        let mut all = vec![];
        let mut listed = vec![];
        let mut ambiguous = false;
        let mut labels = HashSet::new();
        for part in note.split(['(', '[', '【', '「', '《']) {
            let annotation = part
                .trim()
                .trim_end_matches([')', ']', '】', '」', '》'])
                .trim();
            let metadata = account_metadata(annotation);
            let mut part_labels = HashSet::new();
            let mut part_ambiguous = false;
            let mut members = vec![];
            let mut rest = part;
            while !rest.is_empty() {
                if let Some((alias, accounts)) = aliases.iter().find(|(s, _)| {
                    rest.strip_prefix(s).is_some_and(|after| {
                        !after.starts_with(char::is_alphanumeric)
                            || after.starts_with(['と', 'を', 'や'])
                            || [
                                "及び",
                                "および",
                                "ならびに",
                                "並びに",
                                "銀行口座",
                                "証券口座",
                                "口座",
                                "銀行",
                                "証券",
                            ]
                            .iter()
                            .any(|suffix| after.starts_with(suffix))
                    })
                }) {
                    // Count distinct aliases, not the accounts behind one
                    // ticker. A single SPY annotation can identify a fund.
                    let is_note = metadata || account_metadata(alias);
                    if !is_note {
                        labels.insert(*alias);
                        part_labels.insert(*alias);
                        part_ambiguous |= accounts.len() > 1;
                    }
                    for &j in accounts {
                        if i != j && !members.contains(&assets[j].as_str()) {
                            members.push(assets[j].as_str());
                            if !is_note && !listed.contains(&assets[j].as_str()) {
                                listed.push(assets[j].as_str());
                            }
                        }
                    }
                    rest = &rest[alias.len()..];
                }
                if let Some(join) = ["及び", "および", "ならびに", "並びに"]
                    .into_iter()
                    .find(|join| rest.starts_with(join))
                {
                    rest = &rest[join.len()..];
                    continue;
                }
                let Some((_, next)) =
                    rest.split_once(|c: char| !c.is_alphanumeric() || matches!(c, 'と' | 'や'))
                else {
                    break;
                };
                rest = next;
            }
            for &member in &members {
                if !all.contains(&member) {
                    all.push(member);
                }
            }
            ambiguous |= part_ambiguous;
            if members.len() >= 2 {
                groups.push(ComponentGroup {
                    asset,
                    members,
                    ambiguous: part_ambiguous && part_labels.len() >= 2,
                });
            }
        }
        // A token like JPY may label either a currency column or the unit
        // used to report the sum. Check both readings against the values.
        for all in [listed, all] {
            if all.len() >= 2
                && groups
                    .last()
                    .is_none_or(|g| g.asset != asset || g.members != all)
            {
                groups.push(ComponentGroup {
                    asset,
                    members: all,
                    ambiguous: ambiguous && labels.len() >= 2,
                });
            }
        }
    }
    groups
}

fn single_identifier(id: &str) -> bool {
    if id.is_empty() {
        return true;
    }
    let id = id
        .strip_prefix("番号")
        .or_else(|| id.strip_prefix("no."))
        .unwrap_or(id)
        .trim()
        .trim_start_matches([':', '#'])
        .trim();
    let letters = id.trim_end_matches(|c: char| c.is_ascii_digit());
    !id.is_empty()
        && letters.bytes().all(|c| c.is_ascii_alphabetic())
        && !matches!(letters, "x" | "count" | "total" | "all")
}

fn account_metadata(note: &str) -> bool {
    if let Some(year) = note.strip_suffix('年') {
        return year.len() == 4 && year.bytes().all(|c| c.is_ascii_digit());
    }
    matches!(
        note,
        "nisa"
            | "ideco"
            | "jpy"
            | "usd"
            | "円"
            | "円換算"
            | "特定"
            | "一般"
            | "配当込み"
            | "配当金込み"
            | "配当金含む"
            | "配当金を含む"
            | "配当を含む"
            | "源泉徴収あり"
            | "源泉徴収なし"
            | "源泉徴収有"
            | "源泉徴収無"
            | "配当含む"
    ) || note.strip_prefix("s&p").is_some_and(|index| {
        let index = index
            .trim()
            .trim_end_matches("連動")
            .trim_end_matches("指数");
        !index.is_empty() && index.bytes().all(|c| c.is_ascii_digit())
    })
}

// A dividend convention on a return index never exempts another
// component of the same sum.
fn aggregate_note(descriptor: &str, note: &str) -> bool {
    if descriptor == "return"
        && matches!(
            note,
            "配当含む"
                | "配当込み"
                | "配当金込み"
                | "配当を含む"
                | "配当金含む"
                | "配当金を含む"
                | "bondfund"
                | "stockfund"
                | "reitfund"
                | "equitiesfund"
        )
    {
        return false;
    }
    [
        "accounts",
        "全口座",
        "現金",
        "預金",
        "株式",
        "債券",
        "投信",
        "含む",
        "含め",
        "込み",
        "stock",
        "bond",
        "equities",
        "reit",
    ]
    .iter()
    .any(|word| note.contains(word))
}

fn sum_expression(text: &str) -> bool {
    // Keep the whole token around '&'. Only S&P (including S&P500)
    // names an index; ETFs&Preferred lists two components.
    text.contains('+')
        || text
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '&')
            .any(|word| {
                if word.contains('&') {
                    return word.trim_end_matches(|c: char| c.is_ascii_digit()) != "s&p";
                }
                matches!(
                    word,
                    "and" | "plus" | "including" | "incl" | "combined" | "with"
                )
            })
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

fn is_sum_label(name: &str) -> bool {
    if [
        "件数",
        "社数",
        "口座数",
        "銘柄数",
        "合計",
        "合算",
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
    sum_marker(name)
}

fn sum_marker(name: &str) -> bool {
    name.match_indices('計').any(|(i, marker)| {
        let before = &name[..i];
        let after = &name[i + marker.len()..];
        // 計 can end any account or category name. Exclude compounds
        // where it belongs to the asset itself, even before a year or unit.
        let count = after.trim_start_matches(|c: char| c.is_ascii_digit());
        if count.len() < after.len()
            && ["銘柄", "件", "社", "口座"]
                .iter()
                .any(|unit| count.starts_with(unit))
        {
            return true;
        }
        let compound = before.ends_with('時')
            || (before.ends_with('設') && !before.ends_with("建設") && !before.ends_with("施設"))
            || before.ends_with('家') && after.starts_with(['用', '簿']);
        !compound
            && !after.starts_with('量')
            && (!after.starts_with('画') || after.starts_with("画面"))
    })
}

// Match the complete fund descriptor after Total. In particular, Stocks,
// Stock Valuation and Stock Market + Cash are not the name Stock Market.
fn fund_descriptor(mut text: &str) -> bool {
    if let Some((fund, class)) = text.rsplit_once("class")
        && (1..=3).contains(&class.len())
        && class.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        text = fund;
    }
    for suffix in ["admiralshares", "investorshares", "fund", "etf", "index"] {
        text = text.strip_suffix(suffix).unwrap_or(text);
    }
    if matches!(
        text,
        "return" | "returnbond" | "energies" | "stockmarket" | "bondmarket" | "market"
    ) {
        return true;
    }
    ["international", "world", "us"].iter().any(|region| {
        matches!(
            text.strip_prefix(region),
            Some("stock" | "bond" | "stockmarket" | "bondmarket" | "market")
        )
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
    let groups = named_components(&assets);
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
        if !groups.is_empty() {
            let amounts: HashMap<_, _> = day
                .values
                .iter()
                .filter_map(|v| Some((v.asset.as_str(), v.yen?)))
                .collect();
            if let Some(group) = groups.iter().find(|group| {
                let Some(&value) = amounts.get(group.asset) else {
                    return false;
                };
                let values = group.members.iter().filter_map(|m| amounts.get(m).copied());
                value > 0
                    && values.clone().nth(1).is_some()
                    && (group.ambiguous || values.sum::<u64>() == value)
            }) {
                result.errors.push(format!(
                    "{}　{} に複数の明細名が含まれます。合計欄を除いてください",
                    day.date, group.asset
                ));
                continue;
            }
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
