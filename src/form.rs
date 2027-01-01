use crate::field::{TextInput, field};
#[cfg(test)]
use crate::fixtures::sample;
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
pub struct Fields<const N: usize> {
    inputs: [Entity<TextInput>; N],
    original_date: String,
    pub selected: Option<gpui::EntityId>,
    pub picking: bool,
    pub sensitivity: Sensitivity,
    pub dragging: bool,
}
impl<const N: usize> Fields<N> {
    fn new(values: [String; N], cx: &mut App) -> Self {
        Self {
            inputs: values.map(|s| field(s, cx)),
            original_date: String::new(),
            selected: None,
            picking: false,
            sensitivity: Sensitivity::One,
            dragging: false,
        }
    }
    pub fn id(&self) -> gpui::EntityId {
        self.inputs[0].entity_id()
    }
    pub fn text(&self, index: usize, cx: &App) -> String {
        self.inputs[index].read(cx).content.to_string()
    }
    pub fn price_date(&self, index: usize, cx: &App) -> String {
        let field = self.inputs[index].read(cx);
        if field.content.is_empty() {
            return String::new();
        }
        field
            .edited_on
            .clone()
            .unwrap_or_else(|| self.original_date.clone())
    }
    fn read(&self, cx: &App) -> [String; N] {
        self.inputs
            .each_ref()
            .map(|e| e.read(cx).content.to_string())
    }
    pub fn render(&self, labels: [&'static str; N]) -> Div {
        div().flex().flex_wrap().gap_3().children(
            self.inputs
                .iter()
                .zip(labels)
                .filter(|(_, label)| !label.is_empty())
                .map(|(f, label)| {
                    div()
                        .flex()
                        .flex_col()
                        .debug_selector(|| label.to_string())
                        .w(px(if label.starts_with('段') { 480. } else { 232. }))
                        .gap_1()
                        .child(div().text_sm().text_color(rgb(0x426367)).child(label))
                        .child(f.clone())
                }),
        )
    }
}
pub struct Form {
    pub strategy: Strategy,
    pub scroll: gpui::ScrollHandle,
    pub account: Fields<6>,
    pub assets: Vec<Fields<10>>,
    pub products: Vec<Fields<5>>,
}
impl Form {
    pub fn reveal_focus(&self, w: &gpui::Window, cx: &App) {
        let fields = self
            .account
            .inputs
            .iter()
            .chain(self.assets.iter().flat_map(|row| row.inputs.iter()))
            .chain(self.products.iter().flat_map(|row| row.inputs.iter()));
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
                strategy: Strategy::Inverse,
                scroll: Default::default(),
                account: Fields::new(
                    [
                        "".into(),
                        today().to_string(),
                        "".into(),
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
                if cash.cap_bp == FULL {
                    String::new()
                } else {
                    percent(cash.cap_bp)
                },
            ],
            cx,
        );
        let assets: Vec<Fields<10>> = i
            .plan
            .assets
            .iter()
            .filter(|a| a.name != CASH)
            .map(|a| {
                let m = data.markets.iter().find(|m| m.asset == a.name).unwrap();
                let mut row = Fields::new(
                    [
                        a.name.clone(),
                        a.index.clone(),
                        percent(a.base_bp),
                        if !i.plan.strategy.legacy() && a.cap_bp == FULL {
                            String::new()
                        } else {
                            percent(a.cap_bp)
                        },
                        m.price.to_string(),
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
                );
                row.original_date = m.date.clone();
                row.sensitivity = a.sensitivity;
                row
            })
            .collect();
        let products = i
            .plan
            .products
            .iter()
            .map(|p| {
                let h = data.holdings.iter().find(|h| h.product == p.name).unwrap();
                let mut row = Fields::new(
                    [
                        p.name.clone(),
                        p.unit.to_string(),
                        h.quantity.to_string(),
                        h.nav.to_string(),
                        h.source.clone(),
                    ],
                    cx,
                );
                row.original_date = h.date.clone();
                row.selected = assets
                    .iter()
                    .find(|a| a.text(0, cx) == p.asset)
                    .map(Fields::id);
                row
            })
            .collect();
        Self {
            scroll: Default::default(),
            strategy: i.plan.strategy,
            account,
            assets,
            products,
        }
    }
    pub fn add_asset(&mut self, cx: &mut App) {
        let values = Default::default();
        self.assets.push(Fields::new(values, cx))
    }
    pub fn add_product(&mut self, cx: &mut App) {
        let values = Default::default();
        self.products.push(Fields::new(values, cx))
    }
    pub fn asset_name(&self, id: Option<gpui::EntityId>, cx: &App) -> Option<String> {
        self.assets
            .iter()
            .find(|a| Some(a.id()) == id)
            .map(|a| a.text(0, cx))
            .filter(|v| !v.trim().is_empty())
    }
    pub fn allocations(&self, cx: &App) -> Vec<(String, Option<u64>)> {
        std::iter::once((CASH.to_string(), bp(&self.account.text(3, cx)).ok()))
            .chain(self.assets.iter().enumerate().map(|(i, a)| {
                let name = a.text(0, cx);
                (
                    if name.trim().is_empty() {
                        format!("資産 {}", i + 1)
                    } else {
                        name
                    },
                    bp(&a.text(2, cx)).ok(),
                )
            }))
            .collect()
    }
    pub fn read(&self, cx: &App) -> Result<Input> {
        let [cash, date, source, base, funding, cash_cap] = self.account.read(cx);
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
            strategy: self.strategy,
            funding: if self.strategy.legacy() {
                funding
            } else {
                String::new()
            },
            assets: vec![Asset {
                sensitivity: Sensitivity::One,
                name: CASH.into(),
                index: String::new(),
                base_bp: bp(&base).context("現金の基本配分")?,
                cap_bp: if cash_cap.is_empty() {
                    FULL
                } else {
                    bp(&cash_cap).context("現金の上限")?
                },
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
                source,
                ath,
                ath_date,
                ath_source,
                steps,
            ] = row.read(cx);
            let number = n + 1;
            let date = row.price_date(4, cx);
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
                sensitivity: row.sensitivity,
                name,
                index,
                base_bp: bp(&base).with_context(|| format!("資産 {number} の基本配分"))?,
                cap_bp: if self.strategy.legacy() || !cap.is_empty() {
                    bp(&cap).with_context(|| format!("資産 {number} の上限"))?
                } else {
                    FULL
                },
                steps: if self.strategy.legacy() {
                    rules(&steps).with_context(|| format!("資産 {number} のルール"))?
                } else {
                    vec![]
                },
            });
        }
        for (n, row) in self.products.iter().enumerate() {
            let number = n + 1;
            let [name, unit, quantity, nav, source] = row.read(cx);
            let date = row.price_date(3, cx);
            let asset = self
                .asset_name(row.selected, cx)
                .with_context(|| format!("商品 {number} の所属資産を選択してください"))?;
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

#[cfg(test)]
#[gpui::test]
fn keep_dates_and_product_identity(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut input = sample();
        let old = (today() - time::Duration::days(2)).to_string();
        input.data.markets[0].date = old.clone();
        input.data.holdings[0].date = old.clone();
        let mut form = Form::new(Some(&input), cx);
        assert_eq!(form.read(cx).unwrap(), input);
        let new_name = "名前を変更した株式";
        form.assets[0].inputs[0].update(cx, |f, _| f.content = new_name.into());
        let renamed = form.read(cx).unwrap();
        assert_eq!(renamed.plan.products[0].asset, new_name);
        assert_eq!(renamed.data.markets[0].date, old);
        assert_eq!(renamed.data.holdings[0].date, old);
        form.assets[0].inputs[4].update(cx, |f, _| {
            f.content = "7900".into();
            f.edited_on = Some(today().to_string());
        });
        let edited = form.read(cx).unwrap();
        assert_eq!(edited.data.markets[0].date, today().to_string());
        assert_eq!(edited.data.holdings[0].date, old);
        form.assets.remove(0);
        let replacement = Form::new(Some(&renamed), cx).assets.remove(0);
        form.assets.push(replacement);
        assert!(form.read(cx).unwrap_err().to_string().contains("所属資産"));
    })
}

impl Form {
    pub fn values(&self, cx: &App) -> Vec<String> {
        let mut v = vec![format!("{:?}", self.strategy)];
        v.extend(self.account.read(cx));
        for row in &self.assets {
            v.extend(row.read(cx));
            v.push(row.price_date(4, cx));
            v.push(format!("{:?}", row.sensitivity));
        }
        for row in &self.products {
            v.extend(row.read(cx));
            v.push(row.price_date(3, cx));
            v.push(format!("{:?}", row.selected));
        }
        v
    }
}
