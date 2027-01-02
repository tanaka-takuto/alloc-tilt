use crate::field::{TextInput, field};
#[cfg(test)]
use crate::fixtures::sample;
use alloc_tilt::*;
use anyhow::{Context, Result, ensure};
use gpui::{App, Div, Entity, Focusable, div, prelude::*, px, rgb};

pub fn percent(bp: u64) -> String {
    format!("{}.{:02}", bp / 100, bp % 100)
}
pub(crate) fn bp(s: &str) -> Result<u64> {
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    ensure!(
        whole.len() <= 3 && fraction.len() <= 2 && fraction.bytes().all(|b| b.is_ascii_digit()),
        "数値は小数第2位までです"
    );
    let v = whole
        .parse::<u64>()
        .map_err(|_| anyhow::anyhow!("数値を入力してください"))?
        * 100
        + format!("{fraction:0<2}").parse::<u64>()?;
    ensure!(v <= FULL, "数値は100以下です");
    Ok(v)
}
#[derive(IntoElement)]
pub struct Hint(pub gpui::EntityId, pub &'static str, pub gpui::ScrollHandle);
impl RenderOnce for Hint {
    fn render(self, w: &mut gpui::Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state(("hint-state", self.0), cx, |_, cx| {
            (
                cx.focus_handle().tab_stop(true),
                false,
                std::cell::Cell::new(false),
            )
        });
        let (focus, hover, _) = state.read(cx).clone();
        let focused = focus.is_focused(w);
        let reveal = !state.read(cx).2.replace(focused) && focused;
        let visible = hover || focus.is_focused(w);
        div()
            .id(("help", self.0))
            .debug_selector(|| format!("説明 {}", self.1))
            .track_focus(&focus)
            .text_color(rgb(0x176961))
            .rounded_sm()
            .focus(|d| d.bg(rgb(0xc4e5dd)))
            .child("ⓘ")
            .when(reveal, |d| {
                d.child(
                    gpui::canvas(
                        move |b, w, _| {
                            let scroll = self.2;
                            let viewport = scroll.bounds();
                            let mut offset = scroll.offset();
                            offset.y += (viewport.top() + px(12.) - b.top()).max(px(0.))
                                + (viewport.bottom() - px(48.) - b.bottom()).min(px(0.));
                            if offset != scroll.offset() {
                                w.on_next_frame(move |w, _| {
                                    scroll.set_offset(offset);
                                    w.refresh()
                                });
                                w.request_animation_frame()
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .on_hover(move |hover, _, cx| {
                state.update(cx, |s, cx| {
                    s.1 = *hover;
                    cx.notify()
                })
            })
            .when(visible, |d| {
                d.child(
                    gpui::deferred(
                        gpui::anchored()
                            .snap_to_window()
                            .offset(gpui::point(px(0.), px(5.)))
                            .child(
                                div()
                                    .debug_selector(|| format!("ヒント {}", self.1))
                                    .bg(rgb(0x1c4143))
                                    .text_color(rgb(0xffffff))
                                    .rounded_md()
                                    .text_sm()
                                    .p_2()
                                    .w(px(236.))
                                    .child(self.1),
                            ),
                    )
                    .with_priority(1),
                )
            })
    }
}
pub struct Fields<const N: usize> {
    pub(crate) inputs: [Entity<TextInput>; N],
    pub original_quote: Option<Quote>,
    pub managing: bool,
    pub creating: bool,
    original_name: String,
    pub rechecked: Option<(u64, String)>,
    original_date: String,
    pub price_owner: String,
    pub confirmed_name: String,
    pub selected: Option<gpui::EntityId>,
    pub picking: bool,
    pub expanded: bool,
    pub removing: bool,
    pub sensitivity: Sensitivity,
    pub dragging: bool,
}
impl<const N: usize> Fields<N> {
    fn new(values: [String; N], cx: &mut App) -> Self {
        Self {
            creating: false,
            managing: false,
            original_name: values[0].clone(),
            rechecked: None,
            original_quote: None,
            inputs: values.map(|s| field(s, cx)),
            original_date: String::new(),
            price_owner: String::new(),
            confirmed_name: String::new(),
            selected: None,
            picking: false,
            expanded: false,
            removing: false,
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
    fn read(&self, cx: &App) -> [String; N] {
        self.inputs
            .each_ref()
            .map(|e| e.read(cx).content.to_string())
    }
    pub fn render(&self, scroll: &gpui::ScrollHandle, labels: [&'static str; N]) -> Div {
        div().flex().flex_wrap().gap_3().children(
            self.inputs
                .iter()
                .zip(labels)
                .filter(|(_, label)| !label.is_empty())
                .map(|(f, label)| {
                    let help = match label {
                        "許容幅（±ポイント・任意）" => Some("目標50%で2なら48〜52%を許容。空欄は1円差で調整。0は比率のずれを許容しません。"),
                        "配分上限（%・任意）" | "現金の上限（%・任意）" => {
                            Some("上限を超えた分は他の資産に配ります。空欄なら上限なしです。")
                        }
                        "最低保有額（円・任意）" => Some("目標額の下限です。空欄なら0円です。現在の保有額が下回っていても登録できます。"),"現在評価額（円）" => {
                            Some("この商品の保有総額です。変更しても価格の日付は変わりません。")
                        }
                        "過去最高値 ATH（円）" => {
                            Some("現在値と同じ基準で、過去に付けた最高値を入力します。")
                        }
                        "基準価額（円）" => {
                            Some("変更した価格には保有資産の確認日を使います。")
                        }
                        _ => None,
                    };
                    div()
                        .flex()
                        .flex_col()
                        .debug_selector(|| label.to_string())
                        .w(px(if label.starts_with('段') { 480. } else { 232. }))
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .text_sm()
                                .text_color(rgb(0x426367))
                                .child(label)
                                .when_some(help, |d, h| {
                                    d.child(Hint(f.entity_id(), h, scroll.clone()))
                                }),
                        )
                        .child(f.clone())
                }),
        )
    }
}
impl Fields<7> {
    pub fn quote(&self, day: &str, cx: &App) -> Result<Option<Quote>> {
        let [_, _, nav, source, ath, date, peak_source] = self.read(cx);
        if nav.is_empty() && ath.is_empty() && date.is_empty() {
            ensure!(
                source.is_empty(),
                "基準価額を入力するか、価格を元に戻してください"
            );
            return Ok(None);
        }
        let nav = nav.parse::<u64>().context("基準価額は整数です")?;
        ensure!((1..=MAX).contains(&nav), "基準価額を確認してください");
        let confirmed = self.rechecked.as_ref().filter(|(value, _)| *value == nav);
        let unchanged = confirmed.is_none()
            && self.original_quote.as_ref().is_some_and(|q| q.nav == nav)
            && !source.is_empty();
        let day = if unchanged {
            self.original_date.clone()
        } else {
            confirmed.map_or_else(|| day.to_owned(), |(_, date)| date.clone())
        };
        let source = if unchanged {
            source
        } else {
            "手入力".into()
        };
        let peak = if ath.is_empty() && date.is_empty() {
            ensure!(
                peak_source.is_empty(),
                "最高値を入力するか、価格を元に戻してください"
            );
            None
        } else {
            let high = ath.parse::<u64>().context("最高値は整数です")?;
            ensure!((1..=MAX).contains(&high), "最高値を確認してください");
            if nav > high {
                ensure!(
                    self.original_quote
                        .as_ref()
                        .and_then(|q| q.peak.as_ref())
                        .is_some_and(|p| p.nav == high && p.date == date)
                        && !peak_source.is_empty(),
                    "最高値が基準価額を下回っています"
                );
                Some(Peak {
                    nav,
                    date: day.clone(),
                    source: source.clone(),
                })
            } else {
                let same = self
                    .original_quote
                    .as_ref()
                    .and_then(|q| q.peak.as_ref())
                    .is_some_and(|p| p.nav == high && p.date == date);
                Some(Peak {
                    nav: high,
                    date,
                    source: if same && !peak_source.is_empty() {
                        peak_source
                    } else {
                        "手入力".into()
                    },
                })
            }
        };
        Ok(Some(Quote {
            nav,
            date: day,
            source,
            peak,
        }))
    }
    pub fn reset_quote(&mut self, cx: &mut App) {
        self.clear_quote(cx);
        if let Some(q) = &self.original_quote {
            self.original_date = q.date.clone();
            self.price_owner = self.original_name.clone();
            self.inputs[2] = field(q.nav.to_string(), cx);
            self.inputs[3] = field(q.source.clone(), cx);
            if let Some(p) = &q.peak {
                self.inputs[4] = field(p.nav.to_string(), cx);
                self.inputs[5] = field(p.date.clone(), cx);
                self.inputs[6] = field(p.source.clone(), cx);
            }
        }
    }
    pub fn renamed_quote(&self, cx: &App) -> bool {
        !self.price_owner.is_empty()
            && self.confirmed_name != self.text(0, cx)
            && self.price_owner != self.text(0, cx)
            && self.inputs[2..]
                .iter()
                .any(|f| !f.read(cx).content.is_empty())
    }
    pub fn editing_name(&self, window: &gpui::Window, cx: &App) -> bool {
        self.inputs[0].read(cx).focus_handle(cx).is_focused(window)
    }
    pub fn track_quote(&mut self, editing_name: bool, cx: &App) {
        if self.inputs[2..]
            .iter()
            .all(|f| f.read(cx).content.is_empty())
        {
            self.price_owner.clear();
            self.confirmed_name.clear();
        } else if self.price_owner.is_empty() && !editing_name {
            // A price may be entered first. Wait for the full name before tracking renames.
            self.price_owner = self.text(0, cx);
        }
    }
    pub fn clear_quote(&mut self, cx: &mut App) {
        for f in &mut self.inputs[2..] {
            *f = field(String::new(), cx)
        }
        self.rechecked = None;
        self.original_date.clear();
        self.price_owner.clear();
        self.confirmed_name.clear();
    }
}
pub struct PointFields {
    pub amount: Fields<1>,
    pub ratios: Vec<Fields<1>>,
}
impl PointFields {
    pub fn sum(&self, cx: &App) -> Option<u64> {
        self.ratios.iter().map(|r| bp(&r.text(0, cx)).ok()).sum()
    }
}
pub struct Form {
    original_balances: Vec<(String, String)>,
    pub first: Option<Fields<1>>,
    pub points: Vec<PointFields>,
    pub scroll: gpui::ScrollHandle,
    pub account: Fields<7>,
    pub assets: Vec<Fields<5>>,
    pub products: Vec<Fields<7>>,
}
pub(crate) fn reveal_input<'a>(
    fields: impl Iterator<Item = &'a Entity<TextInput>>,
    scroll: &gpui::ScrollHandle,
    w: &gpui::Window,
    cx: &App,
) {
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
    let viewport = scroll.bounds();
    let mut offset = scroll.offset();
    offset.y += (viewport.top() + px(42.) - b.top()).max(px(0.))
        + (viewport.bottom() - px(14.) - b.bottom()).min(px(0.));
    offset.x += (viewport.left() + px(10.) - b.left()).max(px(0.))
        + (viewport.right() - px(10.) - b.right()).min(px(0.));
    scroll.set_offset(offset);
}

#[cfg(test)]
#[gpui::test]
fn peak_is_derived_from_the_draft_and_reversible(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut input = crate::fixtures::weighted_sample();
        let yesterday = (today() - time::Duration::days(1)).to_string();
        input.data.date = yesterday.clone();
        let mut form = Form::new(Some(&input), cx);
        let row = &mut form.products[0];
        row.inputs[2].update(cx, |v, _| v.content = "18000".into());
        let q = row.quote(&yesterday, cx).unwrap().unwrap();
        let peak = q.peak.unwrap();
        assert_eq!(
            (peak.nav, peak.date, peak.source),
            (18000, yesterday.clone(), "手入力".into())
        );
        row.inputs[2].update(cx, |v, _| v.content = "11500".into());
        assert_eq!(
            row.quote(&yesterday, cx).unwrap().unwrap().peak,
            input.data.positions[0].quote.as_ref().unwrap().peak
        );
        row.reset_quote(cx);
        assert_eq!(
            row.quote(&yesterday, cx).unwrap(),
            input.data.positions[0].quote
        );
        row.clear_quote(cx);
        row.inputs[2].update(cx, |v, _| v.content = "18000".into());
        assert!(row.quote(&yesterday, cx).unwrap().unwrap().peak.is_none());
        row.inputs[4].update(cx, |v, _| v.content = "9000".into());
        row.inputs[5].update(cx, |v, _| v.content = "2099-01-01".into());
        assert!(row.quote(&yesterday, cx).is_err());
        row.inputs[5].update(cx, |v, _| v.content = "".into());
        row.inputs[4].update(cx, |v, _| v.content = "20000".into());
        assert!(
            row.quote(&yesterday, cx)
                .unwrap()
                .unwrap()
                .peak
                .unwrap()
                .date
                .is_empty()
        );
    })
}

#[cfg(test)]
#[gpui::test]
fn confirmation_is_for_one_price_day(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut input = crate::fixtures::weighted_sample();
        let old = (today() - time::Duration::days(8)).to_string();
        let q = input.data.positions[0].quote.as_mut().unwrap();
        q.date = (today() - time::Duration::days(9)).to_string();
        let nav = q.nav;
        let mut form = Form::new(Some(&input), cx);
        form.products[0].rechecked = Some((nav, old.clone()));
        let changed = form.read(cx).unwrap();
        assert_eq!(changed.data.positions[0].quote.as_ref().unwrap().date, old);
        assert!(changed.evaluate(today()).unwrap().is_none());
        form.account.inputs[0].update(cx, |v, _| v.content = "0200000".into());
        assert_eq!(form.balance_source(cx), input.data.source);
        form.products[0].inputs[1].update(cx, |v, _| v.content = "123".into());
        assert_eq!(form.read(cx).unwrap().data.source, "手入力");
        form.products[0].inputs[4].update(cx, |v, _| v.content = "".into());
        form.products[0].inputs[5].update(cx, |v, _| v.content = "".into());
        assert!(form.read(cx).is_err());
        form.products[0].reset_quote(cx);
        form.add_product(form.assets[0].id(), cx);
        let p = form.products.last().unwrap();
        p.inputs[0].update(cx, |v, _| v.content = "追加中".into());
        p.inputs[1].update(cx, |v, _| v.content = "123".into());
        assert!(
            form.read(cx)
                .unwrap_err()
                .to_string()
                .contains("追加を完了")
        );
    })
}

impl Form {
    pub fn advance(&self, w: &mut gpui::Window, cx: &mut App) -> bool {
        let fields =
            std::iter::once(&self.account.inputs[0]).chain(self.assets.iter().flat_map(|a| {
                self.products
                    .iter()
                    .filter(move |p| p.selected == Some(a.id()))
                    .flat_map(|p| p.inputs[usize::from(!p.managing)..=1].iter())
            }));
        let mut next = false;
        for e in fields {
            if next {
                e.update(cx, |v, cx| v.focus_selected(w, cx));
                return true;
            }
            let v = e.read(cx);
            next = v.focus_handle(cx).is_focused(w) && !v.composing();
        }
        next
    }
    pub fn focus_amount(&self, index: usize, w: &mut gpui::Window, cx: &mut App) {
        let amount = if index == 0 {
            self.first.as_ref().unwrap()
        } else {
            &self.points[index - 1].amount
        };
        w.focus(&amount.inputs[0].read(cx).focus_handle(cx), cx);
    }
    pub fn focus_first(&self, holdings: bool, w: &mut gpui::Window, cx: &mut App) {
        if holdings {
            self.account.inputs[0].update(cx, |v, cx| v.focus_selected(w, cx));
            return;
        }
        let focus = self.account.inputs[3].read(cx).focus_handle(cx);
        w.focus(&focus, cx);
    }
    pub fn has_visible_focus(&self, holdings: bool, w: &gpui::Window, cx: &App) -> bool {
        let focused = |f: &Entity<TextInput>| f.read(cx).focus_handle(cx).is_focused(w);
        if holdings {
            self.account.inputs[..3].iter().any(focused)
                || self.products.iter().any(|p| {
                    focused(&p.inputs[1])
                        || p.managing && focused(&p.inputs[0])
                        || p.expanded && [2, 4, 5].iter().any(|&i| focused(&p.inputs[i]))
                })
        } else {
            self.account.inputs[3..].iter().any(focused)
                || self.assets.iter().any(|a| a.inputs.iter().any(focused))
                || self.first.iter().any(|p| p.inputs.iter().any(focused))
                || self.points.iter().any(|p| {
                    p.amount.inputs.iter().any(focused)
                        || p.ratios.iter().any(|r| r.inputs.iter().any(focused))
                })
        }
    }
    pub fn reveal_focus(&self, w: &gpui::Window, cx: &App) {
        let fields = self
            .account
            .inputs
            .iter()
            .chain(self.first.iter().flat_map(|f| &f.inputs))
            .chain(self.points.iter().flat_map(|p| {
                p.amount
                    .inputs
                    .iter()
                    .chain(p.ratios.iter().flat_map(|f| &f.inputs))
            }))
            .chain(self.assets.iter().flat_map(|row| row.inputs.iter()))
            .chain(self.products.iter().flat_map(|row| row.inputs.iter()));
        reveal_input(fields, &self.scroll, w, cx);
    }

    pub fn new(i: Option<&Input>, cx: &mut App) -> Self {
        let mut form = Self {
            original_balances: vec![],
            first: None,
            points: vec![],
            scroll: Default::default(),
            account: Fields::new(
                [
                    String::new(),
                    today().to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ],
                cx,
            ),
            assets: vec![],
            products: vec![],
        };
        let minimum = |a: &Asset| {
            if a.minimum_yen == 0 {
                String::new()
            } else {
                a.minimum_yen.to_string()
            }
        };
        let cap = |a: &Asset| {
            if a.cap_bp == FULL {
                String::new()
            } else {
                percent(a.cap_bp)
            }
        };
        if let Some(input) = i.map(Input::current) {
            if let Some(s) = &input.plan.schedule {
                form.first = Some(Fields::new([s.first_yen.to_string()], cx));
                for point in &s.points {
                    form.points.push(PointFields {
                        amount: Fields::new([point.total_yen.to_string()], cx),
                        ratios: point
                            .allocations
                            .iter()
                            .map(|v| Fields::new([percent(v.base_bp)], cx))
                            .collect(),
                    });
                }
            }
            let cash = &input.plan.assets[0];
            let data = &input.data;
            form.account = Fields::new(
                [
                    if data.missing() {
                        String::new()
                    } else {
                        data.cash.to_string()
                    },
                    if data.missing() {
                        today().to_string()
                    } else {
                        data.date.clone()
                    },
                    data.source.clone(),
                    percent(cash.base_bp),
                    cap(cash),
                    minimum(cash),
                    cash.tolerance_bp.map(percent).unwrap_or_default(),
                ],
                cx,
            );
            for a in input.plan.assets.iter().skip(1) {
                let mut row = Fields::new(
                    [
                        a.name.clone(),
                        percent(a.base_bp),
                        cap(a),
                        minimum(a),
                        a.tolerance_bp.map(percent).unwrap_or_default(),
                    ],
                    cx,
                );
                row.sensitivity = a.sensitivity;
                form.assets.push(row);
            }
            for p in &input.plan.products {
                let h = data.positions.iter().find(|h| h.product == p.name).unwrap();
                let q = h.quote.as_ref();
                let peak = q.and_then(|q| q.peak.as_ref());
                let mut row = Fields::new(
                    [
                        p.name.clone(),
                        h.value.to_string(),
                        q.map(|q| q.nav.to_string()).unwrap_or_default(),
                        q.map(|q| q.source.clone()).unwrap_or_default(),
                        peak.map(|v| v.nav.to_string()).unwrap_or_default(),
                        peak.map(|v| v.date.clone()).unwrap_or_default(),
                        peak.map(|v| v.source.clone()).unwrap_or_default(),
                    ],
                    cx,
                );
                if q.is_some() {
                    row.price_owner = p.name.clone();
                }
                row.original_quote = q.cloned();
                row.original_date = q.map(|q| q.date.clone()).unwrap_or_default();
                row.selected = form
                    .assets
                    .iter()
                    .find(|a| a.text(0, cx) == p.asset)
                    .map(Fields::id);
                form.products.push(row);
            }
        } else {
            form.add_asset(cx);
        }
        form.original_balances = form.balances(cx);
        form.account.inputs[0].update(cx, |v, _| v.yen = true);
        for p in &form.products {
            p.inputs[1].update(cx, |v, _| v.yen = true)
        }
        form
    }
    pub fn add_point(&mut self, cx: &mut App) {
        if self.first.is_none() {
            self.first = Some(Fields::new([String::new()], cx));
            return;
        }
        let values: Vec<_> = if let Some(last) = self.points.last() {
            last.ratios.iter().map(|f| f.text(0, cx)).collect()
        } else {
            std::iter::once(self.account.text(3, cx))
                .chain(self.assets.iter().map(|a| a.text(1, cx)))
                .collect()
        };
        self.points.push(PointFields {
            amount: Fields::new([String::new()], cx),
            ratios: values.into_iter().map(|v| Fields::new([v], cx)).collect(),
        });
    }
    pub fn remove_point(&mut self, index: usize) {
        if index > 0 {
            self.points.remove(index - 1);
        } else if self.points.is_empty() {
            self.first = None;
        } else {
            let p = self.points.remove(0);
            self.first = Some(p.amount);
            let mut fields = p.ratios.into_iter();
            self.account.inputs[3] = fields.next().unwrap().inputs[0].clone();
            for (a, f) in self.assets.iter_mut().zip(fields) {
                a.inputs[1] = f.inputs[0].clone();
            }
        }
    }
    pub fn draft_total(&self, cx: &App) -> Option<u64> {
        let cash = self.account.text(0, cx).parse::<u64>().ok()?;
        self.products
            .iter()
            .try_fold(cash, |sum, row| {
                sum.checked_add(row.text(1, cx).parse().ok()?)
            })
            .filter(|v| *v <= MAX)
    }
    pub fn add_asset(&mut self, cx: &mut App) {
        for p in &mut self.points {
            p.ratios.push(Fields::new(["0".into()], cx));
        }
        let values = Default::default();
        self.assets.push(Fields::new(values, cx))
    }
    pub fn add_product(&mut self, id: gpui::EntityId, cx: &mut App) {
        let mut p = Fields::new(Default::default(), cx);
        p.selected = Some(id);
        p.inputs[1].update(cx, |v, _| v.yen = true);
        p.managing = true;
        p.creating = true;
        self.products.push(p)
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
                    bp(&a.text(1, cx)).ok(),
                )
            }))
            .collect()
    }
    pub fn allocation(&self, cx: &App) -> Result<Input> {
        let minimum = |s: &str| {
            if s.is_empty() {
                Ok(0)
            } else {
                s.parse::<u64>().context("0以上の整数を入力してください")
            }
        };
        let [_, _, _, base, cap, min, width] = self.account.read(cx);
        let tolerance = |s: &str| {
            (!s.is_empty())
                .then(|| {
                    bp(s).map_err(|_| {
                        anyhow::anyhow!("0〜100ポイントを小数第2位までで入力してください")
                    })
                })
                .transpose()
        };
        let limit = |s: &str| if s.is_empty() { Ok(FULL) } else { bp(s) };
        let mut assets = vec![Asset {
            sensitivity: Sensitivity::One,
            name: CASH.into(),
            index: String::new(),
            base_bp: bp(&base).context("現金の基本配分")?,
            minimum_yen: minimum(&min).context("現金の最低保有額")?,
            tolerance_bp: tolerance(&width).context("現金の許容幅")?,
            cap_bp: limit(&cap).context("現金の上限")?,
            steps: vec![],
        }];
        for (n, row) in self.assets.iter().enumerate() {
            let [name, base, cap, min, width] = row.read(cx);
            let number = n + 1;
            assets.push(Asset {
                sensitivity: row.sensitivity,
                name,
                index: String::new(),
                base_bp: bp(&base).with_context(|| format!("資産 {number} の基本配分"))?,
                minimum_yen: minimum(&min)
                    .with_context(|| format!("資産 {number} の最低保有額"))?,
                tolerance_bp: tolerance(&width)
                    .with_context(|| format!("資産 {number} の許容幅"))?,
                cap_bp: limit(&cap).with_context(|| format!("資産 {number} の上限"))?,
                steps: vec![],
            });
        }
        let schedule = if let Some(first) = &self.first {
            let first_yen = first
                .text(0, cx)
                .parse()
                .context("最初の設定額を円単位の整数で入力してください")?;
            let mut points = vec![];
            for (n, p) in self.points.iter().enumerate() {
                let number = n + 2;
                let total_yen = p.amount.text(0, cx).parse().with_context(|| {
                    format!("設定 {number} の金額を円単位の整数で入力してください")
                })?;
                let allocations = assets
                    .iter()
                    .zip(&p.ratios)
                    .map(|(a, r)| {
                        Ok(Allocation {
                            asset: a.name.clone(),
                            base_bp: bp(&r.text(0, cx))
                                .with_context(|| format!("設定 {number} の{}の配分", a.name))?,
                        })
                    })
                    .collect::<Result<_>>()?;
                points.push(AllocationPoint {
                    total_yen,
                    allocations,
                });
            }
            Some(Schedule { first_yen, points })
        } else {
            None
        };
        Ok(Input {
            plan: Plan {
                schedule,
                strategy: Strategy::Weighted,
                funding: String::new(),
                assets,
                products: vec![],
            },
            data: Data::absent(),
        })
    }
    fn balances(&self, cx: &App) -> Vec<(String, String)> {
        let amount = |raw: String| raw.parse::<u64>().map(|v| v.to_string()).unwrap_or(raw);
        std::iter::once((amount(self.account.text(0, cx)), self.account.text(1, cx)))
            .chain(
                self.products
                    .iter()
                    .map(|p| (p.text(0, cx), amount(p.text(1, cx)))),
            )
            .collect()
    }
    pub fn balance_source(&self, cx: &App) -> String {
        let source = self.account.text(2, cx);
        if source.is_empty() || self.balances(cx) != self.original_balances {
            "手入力".into()
        } else {
            source
        }
    }
    pub fn read(&self, cx: &App) -> Result<Input> {
        let [cash, date, ..] = self.account.read(cx);
        let mut data = Data {
            cash: cash
                .parse()
                .map_err(|_| anyhow::anyhow!("現金は0以上の整数です"))?,
            date,
            source: self.balance_source(cx),
            markets: vec![],
            holdings: vec![],
            positions: vec![],
        };
        let mut plan = self.allocation(cx)?.plan;
        for (n, row) in self.products.iter().enumerate() {
            let number = n + 1;
            let [name, value, ..] = row.read(cx);
            ensure!(
                !row.creating,
                "商品 {number}「{name}」の追加を完了するか、取り消してください"
            );
            ensure!(
                !row.renamed_quote(cx),
                "商品 {number} の名前が変わりました。価格を引き継ぐか選択してください"
            );
            let quote = row
                .quote(&data.date, cx)
                .with_context(|| format!("商品 {number}「{name}」"))?;
            let asset = self
                .asset_name(row.selected, cx)
                .with_context(|| format!("商品 {number} の所属資産を選択してください"))?;
            data.positions.push(Position {
                product: name.clone(),
                value: value
                    .parse()
                    .with_context(|| format!("商品 {number} の現在評価額は0以上の整数です"))?,
                quote,
            });
            plan.products.push(Product {
                name,
                asset,
                unit: None,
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
}

#[cfg(test)]
#[gpui::test]
fn edit_schedule(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut form = Form::new(Some(&crate::fixtures::weighted_sample()), cx);
        form.add_point(cx);
        form.first.as_ref().unwrap().inputs[0].update(cx, |f, _| f.content = "500000".into());
        form.add_point(cx);
        let p = &form.points[0];
        p.amount.inputs[0].update(cx, |f, _| f.content = "1500000".into());
        for (r, v) in p.ratios.iter().zip(["40", "60", "0"]) {
            r.inputs[0].update(cx, |f, _| f.content = v.into());
        }
        let input = form.read(cx).unwrap();
        assert_eq!(input.calculate(today()).unwrap().rows[0].base_bp, 3000);
        assert_eq!(Form::new(Some(&input), cx).read(cx).unwrap(), input);
        form.add_asset(cx);
        assert_eq!(form.points[0].ratios[3].text(0, cx), "0");
    });
}
#[cfg(test)]
#[gpui::test]
fn keep_dates_and_product_identity(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut strategy = crate::fixtures::weighted_sample();
        strategy.data = Data::absent();
        strategy.plan.products.clear();
        strategy.plan.assets[0].minimum_yen = 100000;
        strategy.plan.assets[1].minimum_yen = MAX;
        strategy.plan.assets[0].tolerance_bp = Some(0);
        strategy.plan.assets[1].tolerance_bp = Some(215);
        let form = Form::new(Some(&strategy), cx);
        assert_eq!(form.allocation(cx).unwrap(), strategy);
        assert!(strategy.evaluate(today()).unwrap().is_none());
        let legacy = Form::new(Some(&sample()), cx);
        assert!(legacy.products[0].text(5, cx).is_empty());
        assert_eq!(legacy.read(cx).unwrap(), sample().current());
        let mut input = crate::fixtures::weighted_sample();
        let old = (today() - time::Duration::days(2)).to_string();
        input.data.positions[0].quote.as_mut().unwrap().date = old.clone();
        let mut form = Form::new(Some(&input), cx);
        assert_eq!(form.read(cx).unwrap(), input);
        let new_name = "名前を変更した株式";
        form.assets[0].inputs[0].update(cx, |f, _| f.content = new_name.into());
        let renamed = form.read(cx).unwrap();
        assert_eq!(renamed.plan.products[0].asset, new_name);
        assert_eq!(renamed.data.positions[0].quote.as_ref().unwrap().date, old);
        form.products[0].inputs[1].update(cx, |f, _| {
            f.content = "12345".into();
        });
        assert_eq!(
            form.read(cx).unwrap().data.positions[0]
                .quote
                .as_ref()
                .unwrap()
                .date,
            old
        );
        form.products[0].inputs[2].update(cx, |f, _| {
            f.content = "7900".into();
        });
        assert_eq!(
            form.read(cx).unwrap().data.positions[0]
                .quote
                .as_ref()
                .unwrap()
                .date,
            today().to_string()
        );
        form.products[0].inputs[0].update(cx, |f, _| f.content = "別の商品".into());
        assert!(form.read(cx).is_err());
        form.products[0].clear_quote(cx);
        assert!(form.read(cx).unwrap().data.positions[0].quote.is_none());
        let row = &mut form.products[0];
        row.inputs[0].update(cx, |f, _| f.content = "".into());
        row.inputs[2].update(cx, |f, _| f.content = "9000".into());
        row.track_quote(false, cx);
        for name in ["海", "海の株式"] {
            row.inputs[0].update(cx, |f, _| f.content = name.into());
            row.track_quote(true, cx);
            assert!(row.price_owner.is_empty());
            assert!(!row.renamed_quote(cx));
        }
        row.track_quote(false, cx);
        assert_eq!(row.price_owner, "海の株式");
        row.inputs[0].update(cx, |f, _| f.content = "別の商品".into());
        row.track_quote(true, cx);
        assert!(row.renamed_quote(cx));
        row.clear_quote(cx);
        form.assets.remove(0);
        let replacement = Form::new(Some(&renamed), cx).assets.remove(0);
        form.assets.push(replacement);
        assert!(form.read(cx).unwrap_err().to_string().contains("所属資産"));
    })
}

impl Form {
    #[cfg(test)]
    pub fn last_amount_bounds(&self, cx: &App) -> gpui::Bounds<gpui::Pixels> {
        self.points.last().unwrap().amount.inputs[0]
            .read(cx)
            .last_bounds
            .unwrap()
    }
    #[cfg(test)]
    pub fn asset_minimum_bounds(&self, n: usize, cx: &App) -> gpui::Bounds<gpui::Pixels> {
        self.assets[n].inputs[3].read(cx).last_bounds.unwrap()
    }
    pub fn values(&self, cx: &App) -> Vec<String> {
        let mut v = Vec::new();
        v.extend(self.account.read(cx));
        for row in &self.assets {
            v.extend(row.read(cx));

            v.push(format!("{:?}", row.sensitivity));
        }
        if let Some(first) = &self.first {
            v.push("schedule".into());
            v.extend(first.read(cx));
            for p in &self.points {
                v.extend(p.amount.read(cx));
                for f in &p.ratios {
                    v.extend(f.read(cx));
                }
            }
        }
        for row in &self.products {
            v.extend(row.read(cx));

            v.push(format!("{:?}-{:?}", row.selected, row.rechecked));
        }
        v
    }
}
