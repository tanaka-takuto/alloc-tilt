use crate::field::{TextInput, field};
use alloc_tilt::*;
use anyhow::{Context, Result, ensure};
use gpui::{App, Div, Entity, Focusable, div, prelude::*, px, rgb};

pub fn percent(bp: u64) -> String {
    format!("{}.{:02}", bp / 100, bp % 100)
}
fn bp(s: &str) -> Result<u64> {
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    ensure!(
        whole.len() <= 3 && fraction.len() <= 2 && fraction.bytes().all(|b| b.is_ascii_digit()),
        "配分・下落率は小数第2位までです"
    );
    let v = whole
        .parse::<u64>()
        .map_err(|_| anyhow::anyhow!("配分・下落率に数値を入力してください"))?
        * 100
        + format!("{fraction:0<2}").parse::<u64>()?;
    ensure!(v <= FULL, "配分・下落率は100以下です");
    Ok(v)
}
fn rules(s: &str) -> Result<Vec<Step>> {
    if s.is_empty() {
        return Ok(vec![]);
    }
    s.split(',')
        .map(|v| {
            let (drop, add) = v
                .split_once('=')
                .context("下落率=上乗せ の形式で入力してください")?;
            Ok(Step {
                drop_bp: bp(drop.trim())?,
                add_bp: bp(add.trim())?,
            })
        })
        .collect()
}
pub struct Fields<const N: usize>([Entity<TextInput>; N]);
impl<const N: usize> Fields<N> {
    fn new(values: [String; N], cx: &mut App) -> Self {
        Self(values.map(|s| field(s, cx)))
    }
    fn read(&self, cx: &App) -> [String; N] {
        self.0.each_ref().map(|e| e.read(cx).content.to_string())
    }
    pub fn render(&self, labels: [&'static str; N]) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children(self.0.iter().zip(labels).map(|(f, label)| {
                div()
                    .flex()
                    .flex_col()
                    .debug_selector(|| label.to_string())
                    .w(px(if label.starts_with('段') { 480. } else { 232. }))
                    .gap_1()
                    .child(div().text_sm().text_color(rgb(0x426367)).child(label))
                    .child(f.clone())
            }))
    }
}
pub struct Form {
    pub scroll: gpui::ScrollHandle,
    pub account: Fields<5>,
    pub assets: Vec<Fields<11>>,
    pub products: Vec<Fields<7>>,
}
impl Form {
    pub fn reveal_focus(&self, w: &gpui::Window, cx: &App) {
        let fields = self
            .account
            .0
            .iter()
            .chain(self.assets.iter().flat_map(|row| row.0.iter()))
            .chain(self.products.iter().flat_map(|row| row.0.iter()));
        let Some(b) = fields
            .filter_map(|field| {
                let f = field.read(cx);
                f.focus_handle(cx)
                    .is_focused(w)
                    .then_some(f.last_bounds)
                    .flatten()
            })
            .next()
        else {
            return;
        };
        let viewport = self.scroll.bounds();
        let mut offset = self.scroll.offset();
        offset.y += (viewport.top() + px(42.) - b.top()).max(px(0.))
            + (viewport.bottom() - px(14.) - b.bottom()).min(px(0.));
        offset.x += (viewport.left() + px(10.) - b.left()).max(px(0.))
            + (viewport.right() - px(10.) - b.right()).min(px(0.));
        self.scroll.set_offset(offset);
    }

    pub fn new(i: Option<&Input>, cx: &mut App) -> Self {
        let Some(i) = i else {
            let mut f = Self {
                scroll: Default::default(),
                account: Fields::new(
                    [
                        "".into(),
                        today().to_string(),
                        "".into(),
                        "".into(),
                        "".into(),
                    ],
                    cx,
                ),
                assets: vec![],
                products: vec![],
            };
            f.add_asset(cx);
            f.add_product(cx);
            return f;
        };
        let data = &i.data;
        let cash = i.plan.assets.iter().find(|a| a.name == CASH).unwrap();
        let account = Fields::new(
            [
                data.cash.to_string(),
                data.date.clone(),
                data.source.clone(),
                percent(cash.base_bp),
                i.plan.funding.clone(),
            ],
            cx,
        );
        let assets = i
            .plan
            .assets
            .iter()
            .filter(|a| a.name != CASH)
            .map(|a| {
                let m = data.markets.iter().find(|m| m.asset == a.name).unwrap();
                Fields::new(
                    [
                        a.name.clone(),
                        a.index.clone(),
                        percent(a.base_bp),
                        percent(a.cap_bp),
                        m.price.to_string(),
                        m.date.clone(),
                        m.source.clone(),
                        m.ath.to_string(),
                        m.ath_date.clone(),
                        m.ath_source.clone(),
                        a.steps
                            .iter()
                            .map(|s| format!("{}={}", percent(s.drop_bp), percent(s.add_bp)))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ],
                    cx,
                )
            })
            .collect();
        let products = i
            .plan
            .products
            .iter()
            .map(|p| {
                let h = data.holdings.iter().find(|h| h.product == p.name).unwrap();
                Fields::new(
                    [
                        p.name.clone(),
                        p.asset.clone(),
                        p.unit.to_string(),
                        h.quantity.to_string(),
                        h.nav.to_string(),
                        h.date.clone(),
                        h.source.clone(),
                    ],
                    cx,
                )
            })
            .collect();
        Self {
            scroll: Default::default(),
            account,
            assets,
            products,
        }
    }
    pub fn add_asset(&mut self, cx: &mut App) {
        let mut values: [String; 11] = Default::default();
        values[5] = today().to_string();
        self.assets.push(Fields::new(values, cx))
    }
    pub fn add_product(&mut self, cx: &mut App) {
        let mut values: [String; 7] = Default::default();
        values[5] = today().to_string();
        self.products.push(Fields::new(values, cx))
    }
    pub fn read(&self, cx: &App) -> Result<Input> {
        let [cash, date, source, base, funding] = self.account.read(cx);
        let mut data = Data {
            cash: cash
                .parse()
                .map_err(|_| anyhow::anyhow!("現金は0以上の整数です"))?,
            date,
            source,
            markets: vec![],
            holdings: vec![],
        };
        let mut plan = Plan {
            funding,
            assets: vec![Asset {
                name: CASH.into(),
                index: String::new(),
                base_bp: bp(&base).context("現金の基本配分")?,
                cap_bp: FULL,
                steps: vec![],
            }],
            products: vec![],
        };
        for (n, row) in self.assets.iter().enumerate() {
            let [
                name,
                index,
                base,
                cap,
                price,
                date,
                source,
                ath,
                ath_date,
                ath_source,
                steps,
            ] = row.read(cx);
            let number = n + 1;
            data.markets.push(Market {
                asset: name.clone(),
                price: price
                    .parse()
                    .map_err(|_| anyhow::anyhow!("資産 {number} の現在値は整数です"))?,
                date,
                source,
                ath: ath
                    .parse()
                    .map_err(|_| anyhow::anyhow!("資産 {number} の最高値は整数です"))?,
                ath_date,
                ath_source,
            });
            plan.assets.push(Asset {
                name,
                index,
                base_bp: bp(&base).with_context(|| format!("資産 {number} の基本配分"))?,
                cap_bp: bp(&cap).with_context(|| format!("資産 {number} の上限"))?,
                steps: rules(&steps).with_context(|| format!("資産 {number} のルール"))?,
            });
        }
        for (n, row) in self.products.iter().enumerate() {
            let number = n + 1;
            let [name, asset, unit, quantity, nav, date, source] = row.read(cx);
            data.holdings.push(Holding {
                product: name.clone(),
                quantity: quantity
                    .parse()
                    .map_err(|_| anyhow::anyhow!("商品 {number} の保有数量は整数です"))?,
                nav: nav
                    .parse()
                    .map_err(|_| anyhow::anyhow!("商品 {number} の基準価額は整数です"))?,
                date,
                source,
            });
            plan.products.push(Product {
                name,
                asset,
                unit: unit
                    .parse()
                    .map_err(|_| anyhow::anyhow!("商品 {number} の基準口数は整数です"))?,
            });
        }
        Ok(Input { plan, data })
    }
}
#[test]
fn percentages() {
    assert_eq!(bp("1.2").unwrap(), 120);
    assert_eq!(bp("0.01").unwrap(), 1);
    assert!(bp("1.001").is_err());
    assert_eq!(rules("10=1, 20=2").unwrap()[1].add_bp, 200);
}
