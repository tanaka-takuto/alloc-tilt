use gpui::AnimationExt;
mod allocation_plot;
mod backfill;
mod contribution;
mod crash;
mod graphs;
mod icon;
mod overview;
mod terminal;
#[cfg(test)]
use crate::fixtures::weighted_sample as sample;
use crate::form::{Form, percent};
use alloc_tilt::*;
use anyhow::Result;
use gpui::{App, Context, Div, SharedString, Window, div, prelude::*, px, relative, rgb};

mod tolerance;
const DRAFT_CONFLICT: &str =
    "下書きの作成後に履歴が変わりました。最新の記録から入力し直してください";

enum Page {
    Crash(crash::Crash),
    Unavailable,
    Edit,
    Holdings,
    Settings,
    Rebalance,
    Preview(Box<Input>, Option<Report>),
    Detail(usize),
    History,
    Start,
}
pub struct Dashboard {
    history: Vec<Entry>,
    form: Form,
    page: Page,
    error: String,
    state: Session,
}
#[derive(Default)]
struct Session {
    deposit: Option<gpui::Entity<crate::field::TextInput>>,
    terminal: terminal::Panel,
    batches: Vec<Batch>,
    manual: Option<backfill::Manual>,
    review: Option<backfill::Review>,
    history_page: usize,
    path: std::path::PathBuf,
    folder_input: Option<gpui::Entity<crate::field::TextInput>>,
    pending: Option<std::path::PathBuf>,
    notice: String,

    holdings: bool,
    original: Vec<String>,
    conflict: bool,
    validating: bool,
    validating_allocation: bool,
    focus_amount: Option<usize>,
    viewport: Option<gpui::Size<gpui::Pixels>>,
    discard: bool,
    read_failed: bool,
    showing_curves: bool,
    constraint_warning: Option<String>,
    displayed_error: String,
    reveal_on_entry: bool,
    was_dirty: bool,
    mouse_down: bool,
    show_names: bool,
    refocus: bool,
    editor_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    dashboard_scroll: gpui::ScrollHandle,
    legend_scroll: gpui::ScrollHandle,
    plot: allocation_plot::Plot,
    hover_asset: Option<usize>,
    hover_source: &'static str,
    ring_asset: Option<usize>,
    hover_point: Option<usize>,
    saved_revision: Option<usize>,
    reduce_motion: bool,
    navigation_focus: Option<gpui::FocusHandle>,
}
fn stack() -> Div {
    div().flex().flex_col().gap_3().flex_shrink_0()
}
fn line() -> Div {
    div().flex().items_center().gap_3().flex_wrap()
}
fn card() -> Div {
    stack()
        .bg(rgb(0xffffff))
        .rounded_lg()
        .p_4()
        .border_1()
        .border_color(rgb(0xdbe5e5))
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.into())
}
fn muted(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(0x526971)).child(text.into())
}
fn allocation_status(sum: u64, incomplete: bool) -> String {
    let mut text = match sum.cmp(&FULL) {
        std::cmp::Ordering::Less => format!("不足 {}%", percent(FULL - sum)),
        std::cmp::Ordering::Greater => format!("超過 {}%", percent(sum - FULL)),
        std::cmp::Ordering::Equal => String::new(),
    };
    if incomplete {
        text.push_str(" 未確定あり")
    }
    text
}
fn money(n: u64) -> String {
    let mut out = String::new();
    for (i, c) in n.to_string().chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.insert(0, ',')
        }
        out.insert(0, c)
    }
    out + " 円"
}
fn asset_label(index: usize, name: &str) -> String {
    if index == 0 || name == format!("資産 {index}") {
        name.to_owned()
    } else {
        format!("資産 {index}　{name}")
    }
}
fn asset_name_view(index: usize, name: &str) -> Div {
    div().min_w_0().max_w_full().child(asset_label(index, name))
}
fn base_label(bp: u64, positive: bool) -> String {
    if bp == 0 && positive {
        "0.01%未満".into()
    } else {
        format!("{}%", percent(bp))
    }
}
fn schedule_view(plan: &Plan, total: Option<u64>, report: Option<&Report>) -> Div {
    let anchors = plan.anchors();
    let max = anchors
        .last()
        .copied()
        .unwrap_or_default()
        .max(total.unwrap_or_default())
        .max(1);
    let mut view = card().child(title("総資産と基本配分"));
    let current = total.map(|v| (plan.base_bps(v), plan.positive_bases(v)));
    let range = total.map(|v| {
        let right = anchors.partition_point(|a| *a <= v);
        if right == 0 || right == anchors.len() || anchors[right - 1] == v {
            let index = right.saturating_sub(1);
            (index, index)
        } else {
            (right - 1, right)
        }
    });
    if let (Some(v), Some((l, r))) = (total, range) {
        let basis = if l == r {
            format!("{} の設定を適用", money(anchors[l]))
        } else {
            format!("{} と {} の間を補間", money(anchors[l]), money(anchors[r]))
        };
        view = view.child(
            div()
                .debug_selector(|| "現在の総資産".into())
                .child(format!("総資産 {}（現金を含む）　{basis}", money(v))),
        );
    } else {
        view = view.child(muted("保有額を入力すると現在位置が表示されます。"));
    }
    view = view.child(muted(format!(
        "横軸 0 円 〜 {}　縦軸 0 〜 100%　灰色は設定額、赤は現在位置",
        money(max)
    )));
    for (n, a) in plan.assets.iter().enumerate() {
        let mut row = line().child(title(asset_label(n, &a.name)).min_w_0().max_w_full());
        if let (Some((l, r)), Some((bases, positive))) = (range, &current) {
            if l != r {
                row = row.child(muted(format!(
                    "両端 {}% → {}%",
                    percent(plan.allocation_at(l, n)),
                    percent(plan.allocation_at(r, n))
                )));
            }
            row = row.child(format!("基本 {}", base_label(bases[n], positive[n])));
            if let Some(report) = report {
                let target = &report.rows[n];
                row = row.child(format!(
                    "→ 目標 {}%（{}）",
                    percent(target.target_bp),
                    money(target.target)
                ));
            }
        } else {
            for (j, &v) in anchors.iter().enumerate() {
                row = row.child(muted(format!(
                    "{} で {}%",
                    money(v),
                    percent(plan.allocation_at(j, n))
                )));
            }
        }
        view = view
            .child(row)
            .child(crate::chart::allocation_curve(plan, total, max, n));
    }
    view
}
fn button(
    label: impl Into<SharedString>,
    cx: &mut Context<Dashboard>,
    action: impl Fn(&mut Dashboard, &mut Context<Dashboard>) -> Result<()> + 'static,
) -> impl IntoElement {
    let label = label.into();
    let destructive = label.contains("外す") || label.contains("削除") || label.contains("破棄");
    let primary = matches!(
        label.as_ref(),
        "計算して確認"
            | "履歴に保存"
            | "アセットアロケーション設定へ"
            | "リバランスへ →"
            | "保有資産へ →"
            | "配分だけ保存"
    );
    div()
        .id(label.clone())
        .debug_selector(|| label.to_string())
        .cursor_pointer()
        .px_3()
        .py_1()
        .text_sm()
        .rounded_md()
        .bg(rgb(if primary { 0x116c63 } else { 0xeaf0f2 }))
        .hover(move |v| {
            v.bg(rgb(if destructive {
                0xffe5d9
            } else if primary {
                0x084e49
            } else {
                0xd9e5e7
            }))
        })
        .text_color(rgb(if primary { 0xffffff } else { 0x22545c }))
        .when(destructive, |d| {
            d.bg(rgb(0xfff8f4)).text_color(rgb(0x993f2e))
        })
        .active(move |d| d.bg(rgb(if primary { 0x063f3a } else { 0xc3dada })))
        .when(
            matches!(
                label.as_ref(),
                "保有資産へ →" | "リバランスへ →" | "アセットアロケーション設定へ" | "再読み込み"
            ),
            |d| {
                d.focusable()
                    .tab_stop(true)
                    .focus_visible(|d| d.bg(rgb(0x214978)).text_color(rgb(0xffffff)))
            },
        )
        .child(label)
        .on_click(
            cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                if event.click_count() > 1 {
                    return;
                }
                this.error.clear();
                this.state.validating = false;
                this.state.validating_allocation = false;
                // Buttons can leave the name field focused even after closing the quote editor.
                if matches!(this.page, Page::Holdings) {
                    for row in &mut this.form.products {
                        row.track_quote(false, cx);
                    }
                }
                let previous = std::mem::discriminant(&this.page);
                if let Err(e) = action(this, cx) {
                    this.error = format!("{e:#}")
                } else if let Some(index) = this.state.focus_amount {
                    this.form.focus_amount(index, window, cx);
                } else if previous != std::mem::discriminant(&this.page)
                    && (matches!(this.page, Page::Edit)
                        || matches!(this.page, Page::Holdings) && this.has_assets(cx))
                {
                    this.form
                        .focus_first(matches!(this.page, Page::Holdings), window, cx);
                }
                cx.notify();
            }),
        )
}
impl Dashboard {
    pub fn new(cx: &mut App) -> Self {
        let mut this = Self {
            history: vec![],
            form: Form::new(None, cx),
            page: Page::Start,
            error: String::new(),
            state: Session::default(),
        };
        if let Err(e) = this.reload(cx) {
            this.state.read_failed = false;
            this.page = Page::Unavailable;
            this.error = format!("{e:#}")
        }
        this
    }
    fn reload(&mut self, cx: &mut App) -> Result<()> {
        self.state.read_failed = true;
        let store = if self.state.path.as_os_str().is_empty() {
            Store::open()?
        } else {
            Store::open_existing()?
        };
        let (history, batches) = self.read_records(&store)?;
        self.history = history;
        self.form = Form::new(self.history.last().map(|e| &e.snapshot.input), cx);
        self.state = Session {
            batches,
            reduce_motion: self.state.reduce_motion,
            manual: self.state.manual.take(),
            review: self.state.review.take(),
            path: store.path().to_owned(),
            original: self.form.values(cx),
            ..Default::default()
        };
        self.page = Page::Start;
        Ok(())
    }
    fn current_store(&self) -> Result<Store> {
        let store = Store::open_existing()?;
        anyhow::ensure!(
            store.path() == self.state.path,
            "保存先が変更されました。再読み込みしてください"
        );
        Ok(store)
    }
    fn draft(&self, cx: &App) -> Result<(Input, Option<Report>)> {
        anyhow::ensure!(!self.state.conflict, DRAFT_CONFLICT);
        if matches!(self.page, Page::Edit) && self.form.account.text(0, cx).is_empty() {
            anyhow::bail!("配分だけ保存するか、保有資産で現金残高を入力してください")
        }
        let input = self.form.read(cx)?;
        input.check_backfill_date(&self.state.batches)?;
        input.check_history(&self.history)?;
        for (row, pos) in self.form.products.iter().zip(&input.data.positions) {
            if !row.price_owner.is_empty() && row.price_owner != pos.product && pos.quote.is_some()
            {
                let mut previous = input.clone();
                let mut renamed = pos.clone();
                renamed.product = row.price_owner.clone();
                previous.data.positions = vec![renamed];
                previous.check_history(&self.history)?;
            }
        }
        let report = input.evaluate(today())?;
        Ok((input, report))
    }
    fn allocation_panel(
        &self,
        cx: &mut Context<Self>,
        report: Option<&Report>,
        compact: bool,
    ) -> Div {
        let mut allocations = self.form.allocations(cx);
        let mut heading = "基本配分";
        let mut positive = vec![false; allocations.len()];
        for (n, (name, _)) in allocations.iter_mut().enumerate() {
            *name = asset_label(n, name);
        }
        if self.form.first.is_some() {
            heading = "最初の基本配分";
            if let (Some(total), Ok(i)) = (self.form.draft_total(cx), self.form.allocation(cx))
                && i.evaluate(today()).is_ok()
            {
                heading = "現在額での基本配分";
                positive = i.plan.positive_bases(total);
                for ((_, base), v) in allocations.iter_mut().zip(i.plan.base_bps(total)) {
                    *base = Some(v);
                }
            }
        }
        let sum: u64 = allocations.iter().filter_map(|(_, v)| *v).sum();
        let incomplete = allocations.iter().any(|(_, v)| v.is_none());
        let status = if sum == 0 && incomplete {
            "目標 100%".into()
        } else {
            allocation_status(sum, incomplete)
        };
        let band = graphs::composition(&allocations, FULL.max(sum), true, &self.state, cx);
        if compact {
            let mut list = line()
                .gap_2()
                .text_sm()
                .id("compact-allocation")
                .track_scroll(&self.state.legend_scroll)
                .overflow_y_scroll()
                .min_h_0();
            for (n, (name, bp)) in allocations.into_iter().enumerate() {
                let pct = bp
                    .map(|v| base_label(v, positive[n]))
                    .unwrap_or_else(|| "未確定".into());
                list = list.child(
                    div()
                        .flex()
                        .gap_1()
                        .max_w_full()
                        .items_center()
                        .child(graphs::swatch(n))
                        .child(
                            div()
                                .id(("compact-name", n))
                                .on_hover(graphs::asset_hover(n, "compact", cx))
                                .when(self.state.hover_asset == Some(n), |d| d.bg(rgb(0xc5e4de)))
                                .max_w(px(150.))
                                .when(!self.state.show_names, |d| d.truncate())
                                .child(name.clone())
                                .tooltip(overview::tip(name)),
                        )
                        .child(pct),
                )
            }
            return stack()
                .bg(rgb(0xeaf1f2))
                .px_4()
                .py_2()
                .gap_1()
                .child(
                    div()
                        .debug_selector(|| format!("合計 {}", percent(sum)))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(format!("{heading}　合計 {}%　{status}", percent(sum))),
                )
                .child(band)
                .child(list);
        }
        let mut bars = stack()
            .flex_shrink_1()
            .min_h_0()
            .id("allocations")
            .track_scroll(&self.state.legend_scroll)
            .overflow_y_scroll();
        for (n, (name, bp)) in allocations.into_iter().enumerate() {
            let label = bp
                .map(|v| base_label(v, positive[n]))
                .unwrap_or_else(|| "未確定".into());
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_shrink_0()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .justify_between()
                        .child(
                            div()
                                .id(("allocation-name", n))
                                .on_hover(graphs::asset_hover(n, "standard", cx))
                                .when(self.state.hover_asset == Some(n), |d| d.bg(rgb(0xc5e4de)))
                                .min_w_0()
                                .when(!self.state.show_names, |d| d.truncate())
                                .child(name.clone())
                                .tooltip(overview::tip(name)),
                        )
                        .child(div().flex_shrink_0().child(label)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(9.))
                        .rounded_md()
                        .bg(rgb(0xdbe5e5))
                        .child(
                            div()
                                .h_full()
                                .rounded_md()
                                .bg(rgb(graphs::color(n)))
                                .w(relative(bp.unwrap_or(0) as f32 / FULL as f32)),
                        ),
                );
            if let Some(r) = report.as_ref().and_then(|r| r.rows.get(n)) {
                row = row.child(muted(format!(
                    "現在 {}%　動的 {}%",
                    percent(r.current_bp),
                    percent(r.target_bp)
                )));
            }
            bars = bars.child(row);
        }
        card()
            .min_h_0()
            .gap_2()
            .child(title(heading))
            .child(
                div()
                    .debug_selector(|| format!("合計 {}", percent(sum)))
                    .text_color(rgb(
                        if sum == FULL && !incomplete || sum == 0 && incomplete {
                            0x096e63
                        } else {
                            0xa23d24
                        },
                    ))
                    .child(format!("合計 {}%　{status}", percent(sum))),
            )
            .child(band)
            .child(bars)
    }
    fn slider(&self, n: usize, cx: &mut Context<Self>) -> Div {
        use gpui::{MouseButton, MouseMoveEvent};
        let selected = self.form.assets[n].sensitivity;
        let reduce = self.state.reduce_motion;
        let track = div()
            .flex()
            .w_full()
            .max_w(px(396.))
            .id(("sensitivity", n))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, _, _, _| {
                    if let Some(row) = s.form.assets.get_mut(n) {
                        row.dragging = false
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, _, _, _| {
                    if let Some(row) = s.form.assets.get_mut(n) {
                        row.dragging = false
                    }
                }),
            )
            .children(Sensitivity::VALUES.map(|value| {
                let active = value == selected;
                let step = f64::from(value);
                div()
                    .flex_1()
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .items_center()
                    .debug_selector(move || format!("感応度 {n} {step}"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            let row = &mut s.form.assets[n];
                            row.dragging = true;
                            row.sensitivity = value;
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                        let row = &mut s.form.assets[n];
                        if row.dragging
                            && e.pressed_button == Some(MouseButton::Left)
                            && row.sensitivity != value
                        {
                            row.sensitivity = value;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .h(px(24.))
                            .child(div().flex_1().h(px(4.)).bg(rgb(if step == 0. {
                                0xffffff
                            } else if step <= f64::from(selected) {
                                0x087467
                            } else {
                                0xc8d9da
                            })))
                            .child(
                                div()
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(rgb(if active { 0x087467 } else { 0x789696 }))
                                    .with_spring(
                                        ("knob", n * 5 + (step * 2.) as usize),
                                        graphs::spring(if active { 18. } else { 9. }, reduce),
                                        |d, v| d.size(px(v.clamp(8., 19.))),
                                    ),
                            )
                            .child(div().flex_1().h(px(4.)).bg(rgb(if step == 2. {
                                0xffffff
                            } else if step < f64::from(selected) {
                                0x087467
                            } else {
                                0xc8d9da
                            }))),
                    )
                    .child(format!("{step:.1}"))
            }));
        stack()
            .gap_1()
            .child(
                line()
                    .child(format!("下落への感応度　{:.1}", f64::from(selected)))
                    .child(crate::form::Hint(
                        self.form.assets[n].id(),
                        "大きいほど下落時に目標配分が増えます。0なら自身の下落には反応しません。",
                        self.form.scroll.clone(),
                    )),
            )
            .child(track)
    }
    fn edit(&self, cx: &mut Context<Self>, preview: &Option<(Input, Report)>) -> Div {
        let mut view = stack();
        if let Some(first) = &self.form.first {
            let allocations = self.form.allocations(cx);
            let sum: Option<u64> = allocations.iter().map(|(_, v)| *v).sum();
            view=view.child(card().child(title("総資産に応じて基本配分を変更"))
                .child(muted("設定額は小さい順に入力します。配分は設定額の間で滑らかに変わり、範囲外では最寄りの設定に固定されます。上限・最低保有額・感応度は共通です。"))
                .child(self.point_header(0,first,sum,cx))
                .child(muted("最初の設定額での配分は、下の現金と各資産の基本配分で編集します。")));
        }
        view = view.child(
            card()
                .child(line().child(graphs::swatch(0)).child(title("現金")))
                .child(self.form.account.render(
                    &self.form.scroll,
                    [
                        "",
                        "",
                        "",
                        "現金の基本配分（%）",
                        "現金の上限（%・任意）",
                        "最低保有額（円・任意）",
                        "許容幅（±ポイント・任意）",
                    ],
                )),
        );
        for (n, f) in self.form.assets.iter().enumerate() {
            view = view.child(
                card()
                    .child(
                        line()
                            .child(
                                line()
                                    .child(graphs::swatch(n + 1))
                                    .child(title(format!("資産 {}", n + 1))),
                            )
                            .justify_between()
                            .child(button(
                                format!("資産 {} を外す…", n + 1),
                                cx,
                                move |s, _| {
                                    anyhow::ensure!(
                                        !s.form
                                            .products
                                            .iter()
                                            .any(|p| p.selected == Some(s.form.assets[n].id())),
                                        "先に保有資産で商品の所属を変更してください"
                                    );
                                    s.form.assets[n].removing = !s.form.assets[n].removing;
                                    Ok(())
                                },
                            ))
                            .when(f.removing, |d| {
                                d.child(button(
                                    format!("資産 {} の削除を確定", n + 1),
                                    cx,
                                    move |s, _| {
                                        anyhow::ensure!(
                                            !s.form
                                                .products
                                                .iter()
                                                .any(|p| p.selected == Some(s.form.assets[n].id())),
                                            "所属商品があります"
                                        );
                                        s.form.assets.remove(n);
                                        s.state.refocus = true;
                                        for p in &mut s.form.points {
                                            p.ratios.remove(n + 1);
                                        }
                                        Ok(())
                                    },
                                ))
                            }),
                    )
                    .child(f.render(
                        &self.form.scroll,
                        [
                            "資産名",
                            "基本配分（%）",
                            "配分上限（%・任意）",
                            "最低保有額（円・任意）",
                            "許容幅（±ポイント・任意）",
                        ],
                    ))
                    .child(self.slider(n, cx))
                    .when_some(preview.as_ref(), |d, (i, r)| {
                        let row = &r.rows[n + 1];
                        d.child(
                            div()
                                .w_full()
                                .rounded_md()
                                .h(px(8.))
                                .bg(rgb(0xdbe5e5))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_md()
                                        .bg(rgb(graphs::color(n + 1)))
                                        .debug_selector(move || format!("動的配分 {n}"))
                                        .with_spring(
                                            ("target-ratio", n),
                                            graphs::spring(
                                                row.target_bp as f32 / FULL as f32,
                                                self.state.reduce_motion,
                                            ),
                                            |d, f| d.w(relative(f.clamp(0., 1.))),
                                        ),
                                ),
                        )
                        .child(crate::chart::plot(i, n + 1, row))
                    }),
            )
        }
        let add = button("＋ 資産を追加", cx, |s, cx| {
            s.form.add_asset(cx);
            Ok(())
        });
        view = view.child(line().child(add));
        if self.form.first.is_none() {
            return view.child(self.allocation_plot(cx)).child(
                card()
                    .child(title("総資産に応じた基本配分（任意）"))
                    .child(muted(
                        "現金を含む総資産に合わせて、複数の設定額の間で配分を滑らかに変えます。",
                    ))
                    .child(line().child(button("金額別の配分を設定", cx, |s, cx| {
                        s.form.add_point(cx);
                        s.state.focus_amount = Some(0);
                        s.form.scroll.set_offset(Default::default());
                        Ok(())
                    }))),
            );
        }
        let names = self.form.allocations(cx);
        for (n, p) in self.form.points.iter().enumerate() {
            let mut ratios = line();
            for (index, ((name, _), f)) in names.iter().zip(&p.ratios).enumerate() {
                ratios = ratios.child(
                    stack()
                        .gap_1()
                        .w(px(232.))
                        .child(div().w_full().child(asset_label(index, name)))
                        .child(f.render(&self.form.scroll, ["配分（%）"])),
                );
            }
            view = view.child(
                card()
                    .child(self.point_header(n + 1, &p.amount, p.sum(cx), cx))
                    .child(ratios),
            );
        }
        view = view.child(line().child(button("＋ 設定額を追加", cx, |s, cx| {
            s.form.add_point(cx);
            s.state.focus_amount = Some(s.form.points.len());
            Ok(())
        })));
        let mut view = view.child(self.allocation_plot(cx));
        if self.state.show_names
            && let Ok(i) = self.form.allocation(cx)
            && i.evaluate(today()).is_ok()
        {
            view = view.child(schedule_view(
                &i.plan,
                self.form.draft_total(cx),
                preview.as_ref().map(|(_, r)| r),
            ));
        }
        view
    }
    fn point_header(
        &self,
        index: usize,
        amount: &crate::form::Fields<1>,
        sum: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Div {
        let number = index + 1;
        let label = if index == 0 && self.form.points.is_empty() {
            "固定配分に戻す".to_owned()
        } else {
            format!("設定 {number} を削除")
        };
        let status = sum
            .map(|v| format!("合計 {}%　{}", percent(v), allocation_status(v, false)))
            .unwrap_or_else(|| "配分を確認してください".into());
        line()
            .child(title(format!("設定 {number}")))
            .child(amount.render(&self.form.scroll, ["総資産（円）"]))
            .child(
                div()
                    .text_color(rgb(if sum == Some(FULL) {
                        0x096e63
                    } else {
                        0xa23d24
                    }))
                    .child(status),
            )
            .child(button(label, cx, move |s, _| {
                s.form.remove_point(index);
                s.state.refocus = true;
                Ok(())
            }))
    }
    fn has_assets(&self, cx: &App) -> bool {
        self.form
            .assets
            .iter()
            .any(|a| !a.text(0, cx).trim().is_empty())
    }
    fn holdings_panel(&self, cx: &mut Context<Self>, compact: bool) -> Div {
        let total = self.form.draft_total(cx);
        let mut items = vec![(CASH.to_owned(), self.form.account.text(0, cx).parse().ok())];
        for (n, a) in self.form.assets.iter().enumerate() {
            let name = a.text(0, cx);
            items.push((
                asset_label(
                    n + 1,
                    if name.trim().is_empty() {
                        "名称未設定"
                    } else {
                        &name
                    },
                ),
                self.holding_sum(a.id(), cx),
            ));
        }
        let mut panel = if compact {
            stack().px_4().py_2().bg(rgb(0xeaf1f2))
        } else {
            card().min_h_0()
        };
        panel = panel.gap_2().child(
            line()
                .justify_between()
                .child(muted("現金と商品の合計"))
                .child(title(
                    total.map(money).unwrap_or_else(|| "金額を確認".into()),
                )),
        );
        if let Some(total) = total.filter(|t| {
            *t > 0
                && items
                    .iter()
                    .try_fold(0u64, |v, (_, a)| v.checked_add((*a)?))
                    == Some(*t)
        }) {
            panel = panel.child(graphs::composition(&items, total, false, &self.state, cx));
        } else {
            panel = panel.child(muted("合計が正のときに内訳を表示します"));
        }
        let mut list = line()
            .gap_2()
            .text_sm()
            .id("holding-legend")
            .track_scroll(&self.state.legend_scroll)
            .min_h_0()
            .overflow_y_scroll();
        for (n, (name, value)) in items.into_iter().enumerate() {
            list = list.child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .max_w_full()
                    .when(!compact, |d| d.w_full().justify_between())
                    .child(graphs::swatch(n))
                    .child(
                        div()
                            .id(("holding-label", n))
                            .on_hover(graphs::asset_hover(n, "holdings", cx))
                            .when(self.state.hover_asset == Some(n), |d| d.bg(rgb(0xc5e4de)))
                            .min_w_0()
                            .when(compact, |d| d.max_w(px(120.)))
                            .when(!self.state.show_names, |d| d.truncate())
                            .child(name.clone())
                            .tooltip(overview::tip(name)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(value.map(money).unwrap_or_else(|| "入力中".into())),
                    ),
            );
        }
        panel.child(list)
    }
    fn holding_sum(&self, id: gpui::EntityId, cx: &App) -> Option<u64> {
        self.form
            .products
            .iter()
            .filter(|p| p.selected == Some(id))
            .try_fold(0u64, |sum, p| sum.checked_add(p.text(1, cx).parse().ok()?))
    }
    fn holdings(&self, cx: &mut Context<Self>) -> Div {
        if !self.has_assets(cx) {
            return card()
                .child(title("先に資産を設定してください"))
                .child(line().child(button(
                    "アセットアロケーション設定へ",
                    cx,
                    |s, cx| {
                        s.navigate(1, cx);
                        Ok(())
                    },
                )));
        }
        let mut view = stack()
            .child(line().child(graphs::swatch(0)).child(title("現金と確認日")))
            .child(self.form.account.render(
                &self.form.scroll,
                [
                    "現金残高（円）",
                    "確認日（YYYY-MM-DD）",
                    "保有状況の取得元",
                    "",
                    "",
                    "",
                    "",
                ],
            ));
        for (idx, a) in self.form.assets.iter().enumerate() {
            let id = a.id();
            let name = a.text(0, cx);
            let items = || {
                self.form
                    .products
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.selected == Some(id))
            };
            if name.trim().is_empty() && items().next().is_none() {
                continue;
            }
            let sum = self.holding_sum(id, cx);
            let name = asset_label(
                idx + 1,
                if name.trim().is_empty() {
                    "名称未設定"
                } else {
                    &name
                },
            );
            let mut group = card().id(("asset-group", idx)).child(
                line()
                    .justify_between()
                    .child(graphs::swatch(idx + 1))
                    .child(
                        div()
                            .id(("holding-name", idx))
                            .flex_1()
                            .min_w(px(140.))
                            .when(!self.state.show_names, |d| d.truncate())
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(name.clone())
                            .tooltip(overview::tip(name)),
                    )
                    .child(
                        title(sum.map(money).unwrap_or_else(|| "入力中".into()))
                            .text_color(rgb(0x09675e)),
                    ),
            );
            for (n, f) in items() {
                let k = n + 1;
                let mut tools = line()
                    .child(button(
                        if f.expanded {
                            "▾ 価格を閉じる"
                        } else if f.text(4, cx).is_empty() {
                            "▸ 価格・ATH（試算用・任意）"
                        } else {
                            "▸ 価格・ATHを編集"
                        },
                        cx,
                        move |s, _| {
                            s.form.products[n].expanded = !s.form.products[n].expanded;
                            s.state.refocus = !s.form.products[n].expanded;
                            Ok(())
                        },
                    ))
                    .child(button(
                        format!("商品 {k} の所属を変更"),
                        cx,
                        move |s, _| {
                            s.form.products[n].picking = !s.form.products[n].picking;
                            Ok(())
                        },
                    ))
                    .child(button(
                        format!("商品 {k} を外す…"),
                        cx,
                        move |s, _| {
                            s.form.products[n].removing = !s.form.products[n].removing;
                            Ok(())
                        },
                    ));
                if f.removing {
                    tools = tools.child(button(
                        format!("商品 {k} の削除を確定"),
                        cx,
                        move |s, _| {
                            s.form.products.remove(n);
                            s.state.refocus = true;
                            Ok(())
                        },
                    ))
                }
                if f.picking {
                    for (j, b) in self.form.assets.iter().enumerate() {
                        let target = b.id();
                        let name = b.text(0, cx);
                        if name.trim().is_empty() {
                            continue;
                        }
                        tools = tools.child(button(
                            format!("資産 {}　{name}", j + 1),
                            cx,
                            move |s, _| {
                                s.form.products[n].selected = Some(target);
                                s.form.products[n].picking = false;
                                Ok(())
                            },
                        ))
                    }
                }
                group = group.child(
                    stack()
                        .id(("product", n))
                        .border_t_1()
                        .border_color(rgb(0xe4ebec))
                        .pt_2()
                        .child(f.render(
                            &self.form.scroll,
                            ["商品名", "現在評価額（円）", "", "", "", "", ""],
                        ))
                        .when(f.renamed_quote(cx), |d| {
                            d.child(
                                line()
                                    .child(format!("「{}」の価格を引き継ぎますか？", f.price_owner))
                                    .child(button(
                                        "同じ商品として引き継ぐ",
                                        cx,
                                        move |s, cx| {
                                            let p = &mut s.form.products[n];
                                            p.confirmed_name = p.text(0, cx);
                                            Ok(())
                                        },
                                    ))
                                    .child(button("価格欄を空にする", cx, move |s, cx| {
                                        s.form.products[n].clear_quote(cx);
                                        s.state.refocus = true;
                                        Ok(())
                                    })),
                            )
                        })
                        .child(tools)
                        .when(f.expanded, |d| {
                            d.child(f.render(
                                &self.form.scroll,
                                [
                                    "",
                                    "",
                                    "現在値（円）",
                                    "現在値の取得元",
                                    "過去最高値 ATH（円）",
                                    "最高値の日付（YYYY-MM-DD）",
                                    "最高値の取得元",
                                ],
                            ))
                            .child(muted(price_day("現在値", f.price_date(2, cx))))
                        }),
                );
            }
            view = view.child(group.child(line().child(button(
                "＋ 商品を追加",
                cx,
                move |s, cx| {
                    s.form.add_product(id, cx);
                    Ok(())
                },
            ))))
        }
        view
    }
}
fn price_day(label: &str, date: String) -> String {
    format!(
        "{label}の日付（自動）　{}",
        if date.is_empty() {
            "入力待ち"
        } else {
            &date
        }
    )
}
fn prior(history: &[Entry], revision: usize) -> Option<&Input> {
    revision
        .checked_sub(2)
        .and_then(|n| history.get(n))
        .map(|e| &e.snapshot.input)
}
fn minimum_label(a: &Asset, value: Option<u64>) -> Div {
    let mut d = line().text_sm().text_color(rgb(0x526971));
    if a.minimum_yen > 0 {
        d = d.child(format!("最低 {}", money(a.minimum_yen)));
        if let Some(v) = value
            && v < a.minimum_yen
        {
            d = d.child(
                div()
                    .text_color(rgb(0x994114))
                    .child(format!("現在の不足 {}", money(a.minimum_yen - v))),
            )
        }
    }
    d
}
fn allocation_summary(input: &Input) -> Div {
    let mut view = card().child(
        div()
            .debug_selector(|| "未算出の理由".into())
            .text_color(rgb(0x994114))
            .child(format!(
                "売買額は未算出　{}",
                input.unavailable(today()).unwrap_or_default()
            )),
    );
    if input.plan.schedule.is_some() {
        view = view.child(schedule_view(&input.plan, input.total(), None));
    }
    if let Some(total) = input.total() {
        view = view
            .child(muted(format!("総資産　確認日 {}", input.data.date)))
            .child(title(money(total)));
        let positive = input.plan.positive_bases(total);
        for (n, ((name, value, bp, base), a)) in input
            .balances()
            .into_iter()
            .zip(&input.plan.assets)
            .enumerate()
        {
            view = view
                .child(
                    line()
                        .justify_between()
                        .child(asset_name_view(n, &name))
                        .child(money(value))
                        .child(if total == 0 {
                            format!("現在 —　基本 {}%", percent(base))
                        } else {
                            format!(
                                "現在 {}%　基本 {}",
                                percent(bp),
                                base_label(base, positive[n])
                            )
                        }),
                )
                .when(a.minimum_yen > 0, |d| {
                    d.child(minimum_label(a, Some(value)))
                })
                .when_some(a.tolerance_bp, |d, w| d.child(tolerance::setting(w)))
                .child(bar(bp, graphs::color(n)))
        }
    } else {
        view = view.child(title(if input.plan.schedule.is_some() {
            "最初の設定と共通の制約"
        } else {
            "基本配分"
        }));
        for (n, a) in input.plan.assets.iter().enumerate() {
            let cap = if a.cap_bp == FULL {
                "上限なし".into()
            } else {
                format!("上限 {}%", percent(a.cap_bp))
            };
            let sensitivity = if a.name == CASH {
                String::new()
            } else {
                format!("　感応度 {:.1}", f64::from(a.sensitivity))
            };
            view = view
                .child(
                    line()
                        .justify_between()
                        .child(asset_name_view(n, &a.name))
                        .child(format!("{}%　{cap}{sensitivity}", percent(a.base_bp))),
                )
                .when(a.minimum_yen > 0, |d| d.child(minimum_label(a, None)))
                .when_some(a.tolerance_bp, |d, w| d.child(tolerance::setting(w)))
                .child(bar(a.base_bp, graphs::color(n)))
        }
    }
    view
}
fn composition(value: u64, subtotal: u64) -> Option<String> {
    (subtotal > 0).then(|| format!("構成 {:.2}%", 100. * value as f64 / subtotal as f64))
}
#[test]
fn composition_requires_a_positive_subtotal() {
    assert_eq!(composition(0, 0), None);
    assert_eq!(composition(0, 1).as_deref(), Some("構成 0.00%"));
    assert_eq!(composition(1, 4).as_deref(), Some("構成 25.00%"));
}

fn detail(i: &Input, r: &Report, narrow: bool, previous: Option<&Input>) -> Div {
    let mut body = stack();
    if i.plan.strategy != Strategy::Weighted || i.unavailable(today()).is_some() {
        body = body.child(
            div()
                .text_color(rgb(0x994114))
                .child("過去の計算結果です。現在の売買額には使えません。"),
        )
    }
    let sum = |sign| {
        r.rows
            .iter()
            .filter(|r| r.asset != CASH && r.trade.signum() == sign)
            .map(|r| r.trade.unsigned_abs())
            .sum()
    };
    let wide = !narrow && r.total < 100_000_000;
    let cell = |s: String, w: f32| div().w(px(w)).flex_shrink_0().text_right().child(s);
    let mut table = card()
        .when_some(r.rebalance, |d, value| d.child(tolerance::decision(value)))
        .child(
            line()
                .gap_6()
                .child(title(format!("買い増し　{}", money(sum(1)))))
                .child(title(format!("売却　{}", money(sum(-1)))))
                .child(muted("商品はご自身で選択")),
        );
    if wide {
        table = table.child(
            line()
                .text_sm()
                .text_color(rgb(0x526971))
                .child(div().flex_1().child("資産"))
                .child(cell("現在評価額".into(), 112.))
                .child(cell("動的目標額".into(), 112.))
                .child(cell("現在 → 目標".into(), 150.))
                .child(cell("売買・現金の提案".into(), 180.)),
        )
    }
    for (n, (row, a)) in r
        .rows
        .iter()
        .zip(&i.plan.assets)
        .enumerate()
        .cycle()
        .skip(1)
        .take(r.rows.len())
    {
        let action = div()
            .debug_selector(|| format!("差額 {}", row.asset))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(if row.asset == CASH || row.trade == 0 {
                0x405660
            } else if row.trade > 0 {
                0x007569
            } else {
                0xa24824
            }))
            .child(trade_text(row))
            .when_some(row.yen_adjustment, |d, delta| {
                d.child(muted(format!("目標額の丸め調整 {delta:+} 円")))
            });
        let ratio = format!("{}% → {}%", percent(row.current_bp), percent(row.target_bp));
        let row_view = if wide {
            line()
                .child(asset_name_view(n, &row.asset).flex_1())
                .child(cell(money(row.value), 112.))
                .child(cell(money(row.target), 112.))
                .child(cell(ratio, 150.))
                .child(action.w(px(180.)).text_right())
        } else {
            stack()
                .gap_1()
                .child(
                    line()
                        .justify_between()
                        .child(asset_name_view(n, &row.asset))
                        .child(action),
                )
                .child(
                    line()
                        .justify_between()
                        .text_sm()
                        .child(format!(
                            "現在 {} → 目標 {}",
                            money(row.value),
                            money(row.target)
                        ))
                        .child(ratio),
                )
        };
        table = table
            .child(row_view.pt_2().border_t_1().border_color(rgb(0xdce6e8)))
            .when_some(row.tolerance.as_ref(), |d, t| d.child(tolerance::status(t)))
            .when(a.minimum_yen > 0, |d| {
                d.child(minimum_label(a, Some(row.value)))
            })
    }
    body = body.child(table);
    if i.plan.schedule.is_some() {
        body = body.child(schedule_view(&i.plan, Some(r.total), Some(r)));
    }
    body = body.child(title("目標の内訳"));
    let current = i.current();
    let positive = i.plan.positive_bases(r.total);
    for (n, (a, row)) in i
        .plan
        .assets
        .iter()
        .zip(&r.rows)
        .enumerate()
        .cycle()
        .skip(1)
        .take(r.rows.len())
    {
        let mut block = stack()
            .gap_1()
            .pb_3()
            .border_b_1()
            .border_color(rgb(0xdbe5e5))
            .child(
                line()
                    .child(title(asset_label(n, &a.name)).min_w_0().max_w_full())
                    .child(format!(
                        "基本 {}　{}",
                        base_label(row.base_bp, positive[n]),
                        crate::chart::cap_text(a.cap_bp, row)
                    )),
            );
        if a.name != CASH {
            block = if row.value == 0 && i.plan.schedule.is_some() {
                block.child(format!(
                    "保有なし・下落率なし　目標 {}%",
                    percent(row.target_bp)
                ))
            } else if i.plan.strategy.legacy() {
                let step = row
                    .matched
                    .as_ref()
                    .map(|s| format!("{}%で＋{} pt", percent(s.drop_bp), percent(s.add_bp)))
                    .unwrap_or_else(|| "該当なし".into());
                block.child(format!(
                    "下落率 {}%　段階 {}　配分 {}% → {}%",
                    percent(row.drop_bp),
                    step,
                    percent(row.base_bp),
                    percent(row.target_bp)
                ))
            } else {
                block.child(format!(
                    "下落率 {}%　感応度 {:.1}　→ 目標 {}%",
                    percent(row.drop_bp),
                    f64::from(a.sensitivity),
                    percent(row.target_bp)
                ))
            };
            if let Some(change) = previous.and_then(|old| i.change(old, &a.name)) {
                block = block.child(muted(format!(
                    "下落率の前回差　価格 {:+.3} pt　評価額構成 {:+.3} pt",
                    change.price_pt_1e5 as f64 / 100000.,
                    change.composition_pt_1e5 as f64 / 100000.
                )))
            }
            if let Some(m) = i.data.markets.iter().find(|m| m.asset == a.name) {
                block = block.child(muted(format!(
                    "旧方式　{}　{} / 最高値 {}　{}",
                    a.index, m.price, m.ath, m.date
                )))
            }
            for p in i.plan.products.iter().filter(|p| p.asset == a.name) {
                let pos = current
                    .data
                    .positions
                    .iter()
                    .find(|h| h.product == p.name)
                    .unwrap();
                block = block.child(line().child(p.name.clone()).child(money(pos.value)));
                if let Some(q) = &pos.quote {
                    block = block.child(muted(format!(
                        "現在値 {}（{}・{}）",
                        money(q.nav),
                        q.date,
                        q.source
                    )));
                    if let Some(peak) = &q.peak {
                        block = block.child(
                            line()
                                .child(muted(format!(
                                    "最高値 {}（{}・{}）",
                                    money(peak.nav),
                                    peak.date,
                                    peak.source
                                )))
                                .child(muted(format!(
                                    "下落 {}%",
                                    percent(
                                        ((peak.nav - q.nav) as u128 * FULL as u128
                                            / peak.nav as u128)
                                            as u64
                                    )
                                )))
                                .when_some(composition(pos.value, row.value), |d, label| {
                                    d.child(muted(label))
                                }),
                        )
                    }
                }
            }
        }
        body = body.child(block)
    }
    body
}
const LABELS: [&str; 9] = [
    "ダッシュボード",
    "アセットアロケーション設定",
    "保有資産",
    "リバランス",
    "履歴",
    "設定",
    "保存前の確認",
    "読み込みエラー",
    "暴落試算",
];
fn trade_text(row: &Row) -> String {
    let trade = match (row.asset == CASH, row.trade.signum()) {
        (_, 0) => return "調整不要".into(),
        (true, 1) => "残高増",
        (true, _) => "残高減",
        (_, 1) => "買い増し",
        _ => "売却",
    };
    format!("{trade} {}", money(row.trade.unsigned_abs()))
}
fn bar(bp: u64, color: u32) -> Div {
    div()
        .w_full()
        .rounded_md()
        .h(px(8.))
        .bg(rgb(0xe4edee))
        .child(
            div()
                .h_full()
                .rounded_md()
                .bg(rgb(color))
                .w(relative(bp as f32 / FULL as f32)),
        )
}
impl Dashboard {
    // Refresh the read-only views independently of the revision a draft was based on.
    fn refresh_records(&mut self, cx: &mut App) -> Result<()> {
        let store = Store::open_existing()?;
        let (history, batches) = self.read_records(&store)?;
        self.state.batches = batches;
        self.apply_records(store.path().to_owned(), history, cx);
        Ok(())
    }
    fn read_records(&self, store: &Store) -> Result<(Vec<Entry>, Vec<Batch>)> {
        let (history, batches) = store.records()?;
        if store.path() == self.state.path {
            anyhow::ensure!(
                history.starts_with(&self.history) && batches.starts_with(&self.state.batches),
                "履歴の欠落または差し替えを検出しました。保存先を復元してください"
            );
        }
        Ok((history, batches))
    }
    fn apply_records(&mut self, path: std::path::PathBuf, history: Vec<Entry>, cx: &mut App) {
        if self.history != history || self.state.path != path {
            if self.state.conflict || self.form.values(cx) != self.state.original {
                self.state.conflict = true;
            } else {
                self.form = Form::new(history.last().map(|e| &e.snapshot.input), cx);
                self.state.original = self.form.values(cx);
            }
            self.history = history;
            self.state.path = path;
        }
    }
    fn navigate(&mut self, n: usize, cx: &mut App) {
        self.state.deposit = None;
        self.error.clear();
        self.state.validating = false;
        self.state.validating_allocation = false;
        self.state.discard = false;
        self.state.read_failed = false;
        if !self.state.path.as_os_str().is_empty()
            && let Err(e) = self.refresh_records(cx)
        {
            self.error = format!("読み込みに失敗しました。{e:#}");
            self.state.read_failed = true;
        }
        self.state.history_page = 0;
        self.state.plot.reset();
        self.state.hover_asset = None;
        self.state.ring_asset = None;
        self.state.hover_point = None;
        self.state.saved_revision = None;
        self.state.dashboard_scroll.set_offset(Default::default());
        self.state.legend_scroll.set_offset(Default::default());
        self.state.folder_input = None;
        self.state.pending = None;
        self.state.notice.clear();
        if n == 1 || n == 2 {
            self.state.holdings = n == 2;
            self.state.reveal_on_entry = true;
            self.form.scroll.set_offset(Default::default());
        }
        self.page = match n {
            0 => Page::Start,
            1 => Page::Edit,
            2 => Page::Holdings,
            3 => Page::Rebalance,
            4 => Page::History,
            8 => Page::Crash(crash::Crash::new(&self.history, cx)),
            _ => {
                self.state.terminal = terminal::Panel::inspect();
                Page::Settings
            }
        };
    }
    fn reveal_tab_target(&self, w: &Window, cx: &App) {
        if matches!(self.page, Page::Start | Page::Rebalance) {
            // Both pages keep their tab stops above the scrollable report.
            self.state.dashboard_scroll.set_offset(Default::default());
        } else if !self.state.plot.reveal(&self.form.scroll, w) {
            self.form.reveal_focus(w, cx);
        }
    }
    fn select_page(&mut self, n: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.navigate(n, cx);
        if n == 1 || (n == 2 && self.has_assets(cx)) {
            self.form.focus_first(n == 2, w, cx)
        }
        cx.notify()
    }
    fn overview(&self, r: &Report, cx: &mut Context<Self>) -> Div {
        let s = &self.history.last().unwrap().snapshot;
        let sum = |sign| {
            r.rows
                .iter()
                .filter(|row| row.asset != CASH && row.trade.signum() == sign)
                .map(|row| row.trade.unsigned_abs())
                .sum()
        };
        let mut view = stack();
        let compact = self.state.viewport.is_some_and(|v| v.width < px(900.));
        let metric = |label: &'static str, value| {
            stack()
                .gap_1()
                .child(muted(label))
                .child(title(money(value)))
        };
        view = view.child(
            card()
                .when(compact, |d| d.p_2().gap_1())
                .when_some(r.rebalance, |d, value| d.child(tolerance::decision(value)))
                .child(muted(format!(
                    "総資産　保有確認日 {}　保存済み #{}",
                    s.input.data.date, s.revision
                )))
                .child(
                    line()
                        .gap_3()
                        .child(
                            div()
                                .text_3xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(money(r.total)),
                        )
                        .child(metric("買い増しの目安", sum(1)))
                        .child(metric("売却の目安", sum(-1)))
                        .child(button("保有資産へ →", cx, |s, cx| {
                            s.navigate(2, cx);
                            Ok(())
                        }))
                        .child(button("リバランスへ →", cx, |s, cx| {
                            s.navigate(3, cx);
                            Ok(())
                        })),
                ),
        );
        let mut rows = div().flex().flex_wrap().gap_3();
        let mut allocation = card().gap_2().when(compact, |d| d.p_2().gap_1()).child(
            line()
                .child(title("資産配分"))
                .child(muted("━ 現在 → ┃ 動的目標　差（pt）")),
        );
        if self.state.show_names {
            allocation = allocation.child(muted(overview::GAP_HINT));
        }
        for (n, (row, a)) in r.rows.iter().zip(&s.input.plan.assets).enumerate() {
            rows = rows.child(
                div()
                    .flex_1()
                    .min_w(px(225.))
                    .rounded_md()
                    .p_2()
                    .id(("comparison", n))
                    .when(
                        self.state.hover_asset.or(self.state.ring_asset) == Some(n),
                        |d| d.bg(rgb(0xe2f2ef)),
                    )
                    .on_hover(graphs::asset_hover(n, "comparison", cx))
                    .child(overview::comparison(n, row, a, self.state.show_names))
                    .when(self.state.show_names, |d| d.child(muted(money(row.value)))),
            );
        }
        allocation = allocation.child(rows);
        let trend = self.trend(cx);
        let distribution = graphs::distribution(r, &self.state, cx);
        if compact {
            view.child(trend).child(allocation).child(distribution)
        } else {
            view.child(
                div()
                    .flex()
                    .gap_3()
                    .child(trend.flex_1().min_w_0())
                    .child(distribution.flex_1().min_w_0()),
            )
            .child(allocation)
        }
    }
    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let mut view = card()
            .child(title(concat!("Alloc Tilt ", env!("CARGO_PKG_VERSION"))))
            .child(line().child(button("更新を確認", cx, |_, _| crate::update::check())))
            .child(self.state.terminal.view(cx))
            .child(title("履歴の保存先"))
            .child(muted("現在のフォルダ"))
            .child(self.state.path.display().to_string())
            .child(format!("保存済み {} 件", self.timeline_count()));
        if let Some(path) = &self.state.pending {
            view = view
                .child(muted("新規作成するフォルダ"))
                .child(path.join(Store::folder()).display().to_string())
                .child(muted(
                    "GUI と CLI の保存先を切り替えます。元の履歴と編集中の下書きは残ります。",
                ))
                .pt_6()
                .child(
                    line()
                        .child(button("キャンセル", cx, |s, _| {
                            s.state.pending = None;
                            Ok(())
                        }))
                        .mt_5()
                        .child(button("コピーして切り替える", cx, |s, cx| {
                            let Some(path) = s.state.pending.take() else {
                                return Ok(());
                            };
                            let result = s.current_store().and_then(|store| {
                                store.relocate_checked(&path, &s.history, &s.state.batches)
                            });
                            if let Ok(next) = &result {
                                s.state.path = next.clone();
                            }
                            s.state.read_failed = true;
                            s.refresh_records(cx)?;
                            s.state.read_failed = false;
                            let next = result?;
                            anyhow::ensure!(s.state.path == next, "保存先が再度変更されました");
                            s.state.notice = "保存先を切り替えました".into();
                            Ok(())
                        })),
                );
        } else if let Some(input) = &self.state.folder_input {
            view = view
                .child(muted("親フォルダの絶対パス"))
                .child(input.clone())
                .child(
                    line()
                        .child(button("キャンセル", cx, |s, _| {
                            s.state.folder_input = None;
                            Ok(())
                        }))
                        .child(button("保存先を確認", cx, |s, cx| {
                            if let Some(input) = &s.state.folder_input {
                                let path =
                                    std::path::PathBuf::from(input.read(cx).content.as_ref());
                                anyhow::ensure!(
                                    path.is_absolute() && path.is_dir(),
                                    "既存フォルダの絶対パスを入力してください"
                                );
                                s.state.pending = Some(path);
                                s.state.folder_input = None;
                            }
                            Ok(())
                        })),
                );
        } else {
            view = view
                .child(
                    line()
                        .child(button("フォルダを選択…", cx, |s, cx| {
                            s.state.notice.clear();
                            let selection = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("選択".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let result = selection.await;
                                let _ = this.update(cx, |s, cx| {
                                    if matches!(s.page, Page::Settings) {
                                        match result {
                                            Ok(Ok(paths)) => {
                                                s.state.pending = paths.and_then(|mut p| p.pop())
                                            }
                                            _ => s.error = "フォルダを選択できませんでした".into(),
                                        }
                                        cx.notify()
                                    }
                                });
                            })
                            .detach();
                            Ok(())
                        }))
                        .child(button("パスを入力", cx, |s, cx| {
                            s.state.notice.clear();
                            s.state.folder_input = Some(crate::field::field(String::new(), cx));
                            Ok(())
                        })),
                )
                .child(
                    div()
                        .text_color(rgb(0x096e63))
                        .child(self.state.notice.clone()),
                );
        }
        view
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for row in &mut self.form.products {
            row.track_quote(row.editing_name(window, cx), cx)
        }
        let compact = window.viewport_size().width < px(900.);
        let narrow = window.viewport_size().width < px(1030.);
        let dirty = self.state.conflict || self.form.values(cx) != self.state.original;
        crate::update::protect_draft(
            dirty
                || self.state.manual.is_some()
                || self.state.review.is_some()
                || self.state.pending.is_some()
                || self.state.folder_input.is_some(),
        );
        let mut constraint_error = None;
        self.state
            .plot
            .focus
            .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
        let editing = matches!(self.page, Page::Edit | Page::Holdings);
        let preview = if editing && !self.state.read_failed {
            let result = self.draft(cx);
            if self.state.validating_allocation {
                self.error = self
                    .form
                    .allocation(cx)
                    .and_then(|i| i.evaluate(today()))
                    .err()
                    .map(|e| format!("{e:#}"))
                    .unwrap_or_default();
            } else if self.state.validating && !self.state.read_failed {
                self.error = result
                    .as_ref()
                    .err()
                    .map(|e| format!("{e:#}"))
                    .unwrap_or_default();
            }
            result.ok().and_then(|(i, r)| {
                if r.is_none() {
                    constraint_error = i.minimum_error();
                }
                r.map(|r| (i, r))
            })
        } else {
            None
        };
        let showing_curves = matches!(self.page, Page::Edit) && preview.is_some();
        let resized = self
            .state
            .viewport
            .replace(window.viewport_size())
            .is_some_and(|v| v != window.viewport_size());
        if std::mem::take(&mut self.state.refocus)
            && editing
            && !self
                .form
                .has_visible_focus(matches!(self.page, Page::Holdings), window, cx)
        {
            self.form
                .focus_first(matches!(self.page, Page::Holdings), window, cx);
            self.state.reveal_on_entry = true;
        }
        let added = self.state.focus_amount.take().is_some();
        let reveal =
            std::mem::take(&mut self.state.reveal_on_entry) || self.state.was_dirty != dirty;
        self.state.was_dirty = dirty;
        if editing {
            let layout_changed = reveal
                || added
                || resized
                || self.error != self.state.displayed_error
                || showing_curves != self.state.showing_curves
                || constraint_error != self.state.constraint_warning;
            let view = cx.weak_entity();
            window.defer(cx, move |w, cx| {
                if let Some(view) = view.upgrade() {
                    let bounds = view.read(cx).form.scroll.bounds();
                    if layout_changed || view.read(cx).state.editor_bounds != Some(bounds) {
                        view.update(cx, |s, cx| {
                            s.state.editor_bounds = Some(bounds);
                            if !s.state.plot.reveal(&s.form.scroll, w) {
                                s.form.reveal_focus(w, cx);
                            }
                        });
                        w.refresh();
                    }
                }
            });
        }
        self.state.displayed_error.clone_from(&self.error);
        self.state.showing_curves = showing_curves;
        self.state.constraint_warning = constraint_error.clone();
        let active = match self.page {
            Page::Start => 0,
            Page::Edit => 1,
            Page::Holdings => 2,
            Page::Rebalance => 3,
            Page::History | Page::Detail(_) => 4,
            Page::Settings => 5,
            Page::Preview(..) => 6,
            Page::Unavailable => 7,
            Page::Crash(_) => 8,
        };
        let mut nav = line().child(
            title(if active == 1 {
                "配分設定"
            } else {
                LABELS[active]
            })
            .when(editing, |t| t.min_w(px(140.)).flex_shrink_0()),
        );
        if let Some(revision) = self.state.saved_revision
            && active == 0
            && !self.state.read_failed
        {
            nav = nav.child(
                div()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0xd9f1e7))
                    .text_color(rgb(0x116353))
                    .child(format!("✓ 保存しました #{revision}")),
            );
        }
        if dirty || self.state.manual.is_some() || self.state.review.is_some() {
            nav = nav.child(div().text_color(rgb(0x994114)).child("下書きあり"));
        }
        if let Page::Crash(c) = &self.page
            && !self.state.read_failed
        {
            nav = stack().gap_1().child(nav).child(c.status(window, cx));
        }
        let current = if matches!(self.page, Page::Start | Page::Rebalance) {
            self.history
                .last()
                .and_then(|e| e.snapshot.current_report(today()).ok())
        } else {
            None
        };
        let (key, body) = match &self.page {
            _ if self.state.read_failed => (
                9,
                card()
                    .child(title("保存済みの記録を確認できません"))
                    .child(button("再試行", cx, move |s, cx| {
                        if matches!(active, 6 | 7) {
                            return s.reload(cx);
                        }
                        s.navigate(active, cx);
                        Ok(())
                    })),
            ),
            Page::Settings => (7, self.settings(cx)),
            Page::Crash(c) => (10, c.view(&self.history, compact, cx)),
            Page::Rebalance if self.state.deposit.is_some() && !self.history.is_empty() => {
                let s = &self.history.last().unwrap().snapshot;
                nav = nav.child(muted(format!(
                    "保存済み #{}　保有確認日 {}",
                    s.revision, s.input.data.date
                )));
                (
                    8,
                    contribution::view(&s.input, self.state.deposit.as_ref().unwrap(), cx),
                )
            }
            Page::Start | Page::Rebalance if !self.history.is_empty() && current.is_none() => {
                let latest = &self.history.last().unwrap().snapshot;
                let status = if latest.input.data.missing() {
                    "配分のみ"
                } else if latest.version < 4 {
                    "旧方式"
                } else if latest.input.minimum_error().is_some() {
                    "配分不可"
                } else if latest.report.is_none() {
                    "評価額のみ"
                } else {
                    "更新が必要"
                };
                nav = nav.child(muted(format!("保存済み #{}・{status}", latest.revision)));
                (
                    10,
                    stack()
                        .child(line().child(button("保有資産へ →", cx, |s, cx| {
                            s.navigate(2, cx);
                            Ok(())
                        })))
                        .when(
                            matches!(self.page, Page::Rebalance)
                                && !latest.input.data.missing()
                                && latest.input.plan.strategy == Strategy::Weighted,
                            |d| d.child(contribution::open(cx)),
                        )
                        .when(
                            active == 0
                                && (latest.input.total().is_some()
                                    || !self.state.batches.is_empty()),
                            |d| d.child(self.trend(cx)),
                        )
                        .child(allocation_summary(&latest.input)),
                )
            }
            Page::Rebalance if !self.history.is_empty() => {
                let s = &self.history.last().unwrap().snapshot;
                nav = nav.child(muted(format!(
                    "保存済み #{}　保有確認日 {}　発注なし",
                    s.revision, s.input.data.date
                )));
                (
                    8,
                    stack().child(contribution::open(cx)).child(detail(
                        &s.input,
                        current.as_deref().unwrap(),
                        narrow,
                        prior(&self.history, s.revision),
                    )),
                )
            }
            Page::Start if !self.history.is_empty() => {
                if !dirty {
                    nav = nav.child(button("再読み込み", cx, |s, cx| s.reload(cx)));
                }
                (0, self.overview(current.as_deref().unwrap(), cx))
            }
            Page::Unavailable => {
                let panel=card().child(title("履歴を読み込めません"))
                    .child("保存先と権限を確認してください。破損時はバックアップからフォルダ全体を復元してください。")
                    .child(line().child(button("再読み込み",cx,|s,cx|s.reload(cx))));
                (5, panel)
            }
            Page::Start | Page::Rebalance if self.history.is_empty() => {
                let start = card()
                    .p_6()
                    .child(title("基本配分を決めましょう"))
                    .child(muted(
                        "現金と各資産の合計を100%にします。保有額は後から入力できます。",
                    ))
                    .child(line().child(button(
                        "アセットアロケーション設定へ",
                        cx,
                        |s, cx| {
                            s.navigate(1, cx);
                            Ok(())
                        },
                    )))
                    .when(active == 0 && !self.state.batches.is_empty(), |v| {
                        v.child(self.trend(cx))
                    });
                if !dirty {
                    nav = nav.child(button("再読み込み", cx, |s, cx| s.reload(cx)));
                }
                (0, start)
            }
            Page::Start | Page::Rebalance => unreachable!(),
            Page::Edit | Page::Holdings => {
                nav = nav
                    .when(self.has_assets(cx), |nav| {
                        nav.child(button("計算して確認", cx, |s, cx| {
                            s.state.discard = false;
                            if !s.state.path.as_os_str().is_empty() {
                                s.state.read_failed = true;
                                s.refresh_records(cx)?;
                                s.state.read_failed = false;
                            }
                            s.state.validating = true;
                            let (input, report) = s.draft(cx)?;
                            s.state.validating = false;
                            s.page = Page::Preview(Box::new(input), report);
                            Ok(())
                        }))
                    })
                    .when(active == 1 && self.has_assets(cx), |nav| {
                        nav.child(button("保有資産へ →", cx, |s, cx| {
                            s.navigate(2, cx);
                            Ok(())
                        }))
                    })
                    .when(!self.state.discard, |d| {
                        d.child(button("変更を破棄…", cx, |s, _| {
                            s.state.discard = true;
                            Ok(())
                        }))
                    })
                    .when(self.state.discard, |d| {
                        d.child(button("キャンセル", cx, |s, _| {
                            s.state.discard = false;
                            Ok(())
                        }))
                        .child(button(
                            "変更を破棄して戻る",
                            cx,
                            |s, cx| s.reload(cx),
                        ))
                    })
                    .when(
                        active == 1
                            && self
                                .history
                                .last()
                                .is_none_or(|e| e.snapshot.input.data.missing()),
                        |d| {
                            d.child(button("配分だけ保存", cx, |s, cx| {
                                anyhow::ensure!(!s.state.conflict, DRAFT_CONFLICT);
                                s.state.validating_allocation = true;
                                let input = s.form.allocation(cx)?;
                                input.evaluate(today())?;
                                s.state.validating_allocation = false;
                                let result = s
                                    .current_store()
                                    .and_then(|store| store.save(s.history.last(), input));
                                let entry = match result {
                                    Ok(e) => e,
                                    Err(err) => {
                                        s.navigate(1, cx);
                                        if !s.state.read_failed {
                                            return Err(err);
                                        }
                                        return Ok(());
                                    }
                                };
                                let mut baseline = s.form.values(cx);
                                let normalized =
                                    Form::new(Some(&entry.snapshot.input), cx).values(cx);
                                baseline.truncate(normalized.len());
                                baseline[..3].clone_from_slice(&normalized[..3]);
                                s.state.original = baseline;
                                let revision = entry.snapshot.revision;
                                s.history.push(entry);
                                s.navigate(0, cx);
                                s.state.saved_revision = Some(revision);
                                Ok(())
                            }))
                        },
                    );
                if active == 1 {
                    (1, self.edit(cx, &preview))
                } else {
                    (6, self.holdings(cx))
                }
            }
            Page::Preview(i, r) => {
                // Never put Save under the previous calculation button.
                nav = line()
                    .child(button("履歴に保存", cx, |s, cx| {
                        if let Page::Preview(i, _) = &s.page {
                            let saved = match s
                                .current_store()
                                .and_then(|store| store.save(s.history.last(), *i.clone()))
                            {
                                Ok(e) => e,
                                Err(err) => {
                                    s.navigate(0, cx);
                                    if !s.state.read_failed && !s.state.conflict {
                                        return Err(err);
                                    }
                                    return Ok(());
                                }
                            };
                            s.reload(cx)?;
                            s.state.saved_revision = Some(saved.snapshot.revision);
                        }
                        Ok(())
                    }))
                    .child(nav)
                    .child(muted("発注なし"))
                    .when_some(r.as_ref(), |d, r| {
                        d.child(muted(format!(
                            "保有確認日 {}　総資産 {}",
                            i.data.date,
                            money(r.total)
                        )))
                    })
                    .child(button("入力に戻る", cx, |s, cx| {
                        s.navigate(if s.state.holdings { 2 } else { 1 }, cx);
                        Ok(())
                    }))
                    .when(!self.error.is_empty(), |bar| {
                        bar.child(button("変更を破棄して再読み込み", cx, |s, cx| s.reload(cx)))
                    });
                (
                    2,
                    r.as_ref()
                        .map(|r| {
                            detail(i, r, narrow, self.history.last().map(|e| &e.snapshot.input))
                        })
                        .unwrap_or_else(|| allocation_summary(i)),
                )
            }
            Page::Detail(n) => {
                let s = &self.history[*n].snapshot;
                nav = nav
                    .child(button("履歴一覧", cx, |s, cx| {
                        s.navigate(4, cx);
                        Ok(())
                    }))
                    .child(format!("{}　記録 #{}", s.as_of, s.revision));
                if s.exceeds_yen_cap() {
                    nav = stack()
                        .child(nav)
                        .child(div().text_color(rgb(0x994114)).child(
                        "旧形式の円丸めで上限を超えています。当時の売買額は使わないでください。",
                    ));
                } else if s.report.is_some() && s.uses_old_roots() {
                    nav = stack().child(nav).child(muted(
                        "旧形式の計算結果です。現在の計算とは端数の配分が異なる場合があります。",
                    ));
                }
                (
                    3,
                    s.report
                        .as_ref()
                        .map(|r| detail(&s.input, r, narrow, prior(&self.history, s.revision)))
                        .unwrap_or_else(|| allocation_summary(&s.input)),
                )
            }
            Page::History => {
                if !dirty && self.state.manual.is_none() && self.state.review.is_none() {
                    nav = nav.child(button("↻ 再読み込み", cx, |s, cx| {
                        s.navigate(4, cx);
                        Ok(())
                    }));
                }
                self.history_view(cx)
            }
        };
        let shortcuts = matches!(
            self.page,
            Page::Start | Page::Edit | Page::Holdings | Page::Rebalance
        ) && !self.state.read_failed
            && !self.state.discard;
        let scroll_page = matches!(active, 0 | 3);
        let focus_navigation = shortcuts && (scroll_page || active == 2 && !self.has_assets(cx));
        let focus = self
            .state
            .navigation_focus
            .get_or_insert_with(|| cx.focus_handle());
        if focus_navigation && !focus.contains_focused(window, cx) {
            window.focus(focus, cx);
        }
        let mut side = stack()
            .w(px(if compact { 162. } else { 238. }))
            .h_full()
            .bg(rgb(0xe8eef0))
            .text_color(rgb(0x29474c))
            .p_2()
            .gap_1()
            .child(
                div()
                    .p_3()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Alloc Tilt"),
            )
            .pb_3();
        if active != 7 {
            for n in [0, 1, 2, 3, 8, 4, 5] {
                let label = LABELS[n];
                let selected =
                    active == n || active == 6 && n == if self.state.holdings { 2 } else { 1 };
                side =
                    side.child(
                        div()
                            .id(("nav", n))
                            .debug_selector(|| label.to_owned())
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_3()
                            .px_2()
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .when(selected, |d| {
                                d.bg(rgb(0xc5e4de)).font_weight(gpui::FontWeight::BOLD)
                            })
                            .hover(|d| d.bg(rgb(0xd4e7e6)))
                            .active(|d| d.bg(rgb(0xaed6d0)))
                            .when(scroll_page && shortcuts && n < 3, |d| {
                                d.focusable()
                                    .tab_stop(true)
                                    .focus_visible(|d| d.bg(rgb(0xb4d1f3)))
                            })
                            .child(icon::nav(n, selected))
                            .child(div().flex_1().min_w_0().child(
                                if n == 0 && compact && shortcuts {
                                    "ホーム"
                                } else if n == 1 && (compact || shortcuts) {
                                    "配分設定"
                                } else {
                                    label
                                },
                            ))
                            .when(n < 3 && shortcuts, |d| {
                                d.child(muted(format!("⌘{}", n + 1)))
                            })
                            .on_click(cx.listener(move |s, _, w, cx| s.select_page(n, w, cx))),
                    );
            }
        }
        if shortcuts && active == 3 {
            side = side.child(muted("PgUp / PgDn　画面").p_2());
        } else if shortcuts {
            side = side
                .child(
                    muted(if self.state.show_names {
                        "⌘/ 詳細を閉じる"
                    } else {
                        "⌘/ 名前と説明"
                    })
                    .p_2(),
                )
                .child(
                    muted(
                        if active == 0
                            || self
                                .state
                                .plot
                                .focus
                                .as_ref()
                                .is_some_and(|f| f.is_focused(window))
                        {
                            "PgUp / PgDn　画面"
                        } else {
                            "PgUp / PgDn　内訳"
                        },
                    )
                    .px_2(),
                )
                .child(
                    div()
                        .id("motion")
                        .cursor_pointer()
                        .rounded_md()
                        .p_2()
                        .hover(|d| d.bg(rgb(0xd4e7e6)))
                        .child(muted(if self.state.reduce_motion || cx.reduce_motion() {
                            "⌘. 動きの抑制 ON"
                        } else {
                            "⌘. 動きを抑える"
                        }))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.state.reduce_motion = !s.state.reduce_motion;
                            cx.notify()
                        })),
                );
        }
        if shortcuts && active == 1 {
            side = side.child(muted("⌘G 基本配分グラフ").p_2());
        }
        div()
            .size_full()
            .flex()
            .bg(rgb(0xf9fbfc))
            .text_color(rgb(0x17323a))
            .text_size(px(15.))
            .when(focus_navigation, |d| d.track_focus(focus))
            .when(focus_navigation || editing, |d| d
                .on_action(cx.listener(|s,_:&crate::field::Tab,w,cx|{
                    w.focus_next(cx);
                    s.reveal_tab_target(w,cx);
                    cx.notify();
                }))
                .on_action(cx.listener(|s,_:&crate::field::Prev,w,cx|{
                    w.focus_prev(cx);
                    s.reveal_tab_target(w,cx);
                    cx.notify();
                })))
            .capture_any_mouse_down(cx.listener(|s,e: &gpui::MouseDownEvent,_,_| { if e.button == gpui::MouseButton::Left {s.state.mouse_down=true;} }))
            .capture_any_mouse_up(cx.listener(|s,e: &gpui::MouseUpEvent,_,_| { if e.button == gpui::MouseButton::Left {s.state.mouse_down=false;} }))
            .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(|s,_,_,_|s.state.mouse_down=false))
            .when(shortcuts, |d| d.capture_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, w, cx| {
                if !s.state.mouse_down && e.keystroke.modifiers == gpui::Modifiers::default() && matches!(e.keystroke.key.as_str(),"pageup"|"pagedown") {
                    if scroll_page && let Some(root)=&s.state.navigation_focus {
                        w.focus(root,cx);
                    }
                    let scroll=if scroll_page {&s.state.dashboard_scroll} else if s.state.plot.focus.as_ref().is_some_and(|f|f.is_focused(w)){&s.form.scroll} else {&s.state.legend_scroll};
                    let dy=scroll.bounds().size.height*if e.keystroke.key=="pageup"{0.85}else{-0.85};
                    scroll.set_offset(scroll.offset()+gpui::point(px(0.),dy));cx.stop_propagation();cx.notify();return;
                }
                if s.state.mouse_down || e.is_held || e.prefer_character_input || e.keystroke.modifiers != gpui::Modifiers::command() { return; }
                let n = match e.keystroke.key.as_str() {
                    "1" => 0,
                    "2" => 1,
                    "3" => 2,
                    "g" if active==1=>{w.focus(s.state.plot.focus.as_ref().unwrap(),cx);s.state.plot.reveal(&s.form.scroll,w);cx.notify();cx.stop_propagation();return;},
                    "." if active!=3 => {s.state.reduce_motion = !s.state.reduce_motion;cx.stop_propagation();cx.notify();return;} ,
                    "/" if active!=3 => { s.state.show_names = !s.state.show_names; s.state.reveal_on_entry=true; cx.stop_propagation(); cx.notify(); return; },
                    _ => return,
                };
                cx.stop_propagation();
                if active != n {s.select_page(n,w,cx)}
            })))
            .child(side.id("sidebar").overflow_y_scroll())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(nav.p_4().when(active==0 && compact,|d|d.py_2()).flex_shrink_0()).when_some(constraint_error,|d,reason|d.child(div().p_2().bg(rgb(0xffe9dc)).text_color(rgb(0x8a341f)).child(reason)))
                    .when(editing && self.history.last().is_some_and(|e|e.snapshot.version<4),|d|d.child(div().bg(rgb(0xffe9dc)).p_2().child("旧方式から商品別の逆数配分に切り替えます。段階と原資は引き継ぎません。商品の最高値を入力してください。")))
                    .when(self.state.conflict,|d|d.child(div().p_2().bg(rgb(0xffe9dc)).text_color(rgb(0x8a341f)).child("履歴または保存先が変わりました。下書きは保存できません。「保有資産」で変更を破棄し、入力し直してください。")))
                    .when(!self.error.is_empty() && !(self.state.conflict && self.error == DRAFT_CONFLICT), |d| {
                        d.child(
                            div()
                                .p_3()
                                .bg(rgb(0xffe9dc))
                                .text_color(rgb(0x8a341f))
                                .child(self.error.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .when(window.viewport_size().width < px(1080.), |d| d.flex_col())
                            .when(window.viewport_size().width < px(1080.) && key == 6 && self.has_assets(cx),|d|d.child(self.holdings_panel(cx,true).max_h(relative(0.32))))
                            .when(window.viewport_size().width < px(1080.) && key == 1, |d| {
                                d.child(
                                    self.allocation_panel(cx, preview.as_ref().map(|(_, r)| r),true)
                                        .max_h(px(126.))
                                        .max_h(relative(0.38)),
                                )
                            })
                            .child(
                                div()
                                    .id(("body", key as usize))
                                    .min_w_0()
                                    .min_h_0()
                                    .flex_1()
                                    .overflow_scroll()
                                    .when(scroll_page,|d|d.track_scroll(&self.state.dashboard_scroll))
                                    .when(key==11,|d|{
                                        let m=self.state.manual.as_ref().unwrap();
                                        d.track_scroll(&m.scroll)
                                        .on_action(cx.listener(|s,_:&crate::field::Tab,w,cx|{w.focus_next(cx);if let Some(m)=&s.state.manual{m.reveal(w,cx)}cx.notify()}))
                                        .on_action(cx.listener(|s,_:&crate::field::Prev,w,cx|{w.focus_prev(cx);if let Some(m)=&s.state.manual{m.reveal(w,cx)}cx.notify()}))
                                    })
                                    .when(active == 8, |d| {
                                        let Page::Crash(c) = &self.page else { unreachable!() };
                                        d.track_scroll(&c.scroll)
                                            .on_action(cx.listener(|s, _: &crate::field::Tab, w, cx| {
                                                w.focus_next(cx);
                                                if let Page::Crash(c) = &s.page { c.reveal(w, cx); }
                                                cx.notify()
                                            }))
                                            .on_action(cx.listener(|s, _: &crate::field::Prev, w, cx| {
                                                w.focus_prev(cx);
                                                if let Page::Crash(c) = &s.page { c.reveal(w, cx); }
                                                cx.notify()
                                            }))
                                    })
                                    .when(editing,|d|d.track_scroll(&self.form.scroll))
                                    .child(div().p_5().when(active==0 && compact,|d|d.p_2()).child(body)),
                            )
                            .when(window.viewport_size().width >= px(1080.) && key == 6 && self.has_assets(cx),|d|d.child(self.holdings_panel(cx,false).w(px(254.)).my_5().mr_5()))
                            .when(window.viewport_size().width >= px(1080.) && key == 1, |d| {
                                d.child(
                                    self.allocation_panel(cx, preview.as_ref().map(|(_, r)| r),false)
                                        .w(px(230.))
                                        .my_5()
                                        .mr_5(),
                                )
                            }),
                    ),
            )
    }
}

#[cfg(test)]
#[gpui::test]
fn added_amount_receives_input_and_stays_visible(cx: &mut gpui::TestAppContext) {
    for (width, height) in [(1100., 780.), (640., 600.)] {
        let (view, cx) = cx.add_window_view(|_, cx| {
            crate::field::bind(cx);
            let mut i = sample();
            i.plan.products.clear();
            i.data = Data::absent();
            Dashboard {
                form: Form::new(Some(&i), cx),
                history: vec![],
                page: Page::Edit,
                error: String::new(),
                state: Session::default(),
            }
        });
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        let click_scrolled = |cx: &mut gpui::VisualTestContext, label: &'static str| {
            let center = cx.debug_bounds(label).unwrap().center();
            view.update(cx, |s, cx| {
                let scroll = &s.form.scroll;
                scroll.set_offset(
                    scroll.offset() + gpui::point(px(0.), scroll.bounds().center().y - center.y),
                );
                cx.notify();
            });
            cx.run_until_parked();
            let p = cx.debug_bounds(label).unwrap().center();
            cx.simulate_click(p, Default::default());
            cx.run_until_parked();
        };
        click_scrolled(cx, "金額別の配分を設定");
        cx.simulate_input("500000");
        cx.run_until_parked();
        click_scrolled(cx, "＋ 設定額を追加");
        cx.simulate_input("1");
        cx.run_until_parked();
        view.read_with(cx, |s, cx| {
            assert_eq!(s.form.first.as_ref().unwrap().text(0, cx), "500000");
            assert_eq!(s.form.points[0].amount.text(0, cx), "1");
            assert!(
                s.form
                    .scroll
                    .bounds()
                    .contains(&s.form.last_amount_bounds(cx).center())
            );
        });
        cx.simulate_resize(gpui::size(px(640.), px(600.)));
        cx.run_until_parked();
        view.read_with(cx, |s, cx| {
            assert!(
                s.form
                    .scroll
                    .bounds()
                    .contains(&s.form.last_amount_bounds(cx).center())
            )
        });
        view.update(cx, |s, cx| {
            let scroll = &s.form.scroll;
            let dy = scroll.bounds().bottom() - px(14.) - s.form.last_amount_bounds(cx).bottom();
            scroll.set_offset(scroll.offset() + gpui::point(px(0.), dy));
            cx.notify();
        });
        cx.run_until_parked();
        let save = cx.debug_bounds("配分だけ保存").unwrap().center();
        cx.simulate_click(save, Default::default());
        cx.run_until_parked();
        view.read_with(cx, |s, cx| {
            assert!(
                s.form
                    .scroll
                    .bounds()
                    .contains(&s.form.last_amount_bounds(cx).center())
            );
            assert!(s.error.contains("設定 2"), "{}", s.error)
        });
        cx.simulate_input("0000000");
        cx.run_until_parked();
        view.read_with(cx, |s, cx| {
            assert!(s.error.is_empty(), "{}", s.error);
            assert_eq!(
                s.form.allocation(cx).unwrap().plan.anchors(),
                [500000, 10000000]
            );
        });
    }
}
#[cfg(test)]
#[gpui::test]
fn schedule_editor_preserves_drafts(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut i = sample();
        i.plan.schedule = Some(Schedule {
            first_yen: 500000,
            points: vec![AllocationPoint {
                total_yen: 1500000,
                allocations: i
                    .plan
                    .assets
                    .iter()
                    .zip([4000, 6000, 0])
                    .map(|(a, base_bp)| Allocation {
                        asset: a.name.clone(),
                        base_bp,
                    })
                    .collect(),
            }],
        });
        let form = Form::new(Some(&i), cx);
        Dashboard {
            state: Session {
                original: form.values(cx),
                ..Default::default()
            },
            form,
            page: Page::Edit,
            history: vec![],
            error: String::new(),
        }
    });
    for width in [1200., 820.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("現在の総資産").is_some());
        view.read_with(cx, |s, cx| {
            assert_eq!(s.draft(cx).unwrap().1.unwrap().rows[0].base_bp, 3000)
        });
    }
    let click = |cx: &mut gpui::VisualTestContext, label: &'static str| {
        let point = cx.debug_bounds(label).unwrap().center();
        cx.simulate_click(point, gpui::Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "設定 1 を削除");
    view.update(cx, |s, cx| {
        assert_eq!(s.form.allocation(cx).unwrap().plan.assets[0].base_bp, 4000);
        s.form.add_point(cx);
        let draft = s.form.values(cx);
        assert_ne!(draft, s.state.original);
        s.navigate(2, cx);
        s.navigate(1, cx);
        assert_eq!(s.form.values(cx), draft);
        assert!(s.draft(cx).is_err());
        s.form.remove_point(1);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "固定配分に戻す");
    view.read_with(cx, |s, cx| {
        assert!(s.draft(cx).unwrap().0.plan.schedule.is_none())
    });
}
#[cfg(test)]
#[gpui::test]
fn operation_flow(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        Dashboard {
            history: vec![],
            form: Form::new(None, cx),
            page: Page::Start,
            error: String::new(),
            state: Session {
                original: Form::new(None, cx).values(cx),
                ..Default::default()
            },
        }
    });
    fn click(cx: &mut gpui::VisualTestContext, label: &'static str) {
        let b = cx
            .debug_bounds(label)
            .unwrap_or_else(|| panic!("missing {label}"));
        let mut p = b.center();
        if matches!(label, "現金残高（円）" | "現金の基本配分（%）" | "商品名") {
            p.y = b.bottom() - px(12.);
        }
        cx.simulate_click(p, gpui::Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_resize(gpui::size(px(1100.), px(800.)));
    cx.run_until_parked();
    click(cx, "リバランス");
    assert!(cx.debug_bounds("アセットアロケーション設定へ").is_some());
    click(cx, "アセットアロケーション設定へ");
    assert!(cx.debug_bounds("計算して確認").is_none());
    view.update(cx, |s, cx| {
        assert!(matches!(s.page, Page::Edit));
        assert!(s.form.account.text(0, cx).is_empty());
        s.form = Form::new(Some(&sample()), cx);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "保有資産");
    let info = cx
        .debug_bounds("説明 この商品の保有総額です。変更しても価格の日付は変わりません。")
        .unwrap()
        .center();
    cx.simulate_mouse_move(info, None, Default::default());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("ヒント この商品の保有総額です。変更しても価格の日付は変わりません。")
            .is_some()
    );
    click(cx, "アセットアロケーション設定");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("ヒント 上限を超えた分は他の資産に配ります。空欄なら上限なしです。")
            .is_some()
    );
    click(cx, "保有資産");
    click(cx, "商品 1 の所属を変更");
    click(cx, "資産 1　海の株式");
    for label in [
        "履歴",
        "設定",
        "ダッシュボード",
        "アセットアロケーション設定",
    ] {
        click(cx, label);
        view.read_with(cx, |s, cx| {
            assert_eq!(s.draft(cx).unwrap().1.unwrap().total, 1_000_000)
        });
    }
    for (value, total) in [
        ("15", "合計 95.00"),
        ("31", "合計 111.00"),
        ("20", "合計 100.00"),
    ] {
        click(cx, "現金の基本配分（%）");
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(value);
        cx.run_until_parked();
        assert!(cx.debug_bounds(total).is_some(), "{total}");
    }
    click(cx, "現金の基本配分（%）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("15");
    click(cx, "保有資産");
    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("x");
    click(cx, "計算して確認");
    view.read_with(cx, |s, _| {
        assert!(matches!(s.page, Page::Holdings), "{}", s.error);
        assert_eq!(s.error, "現金は0以上の整数です");
    });
    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("240000");
    cx.run_until_parked();
    view.read_with(cx, |s, _| {
        assert!(s.error.contains("合計を100%"), "{}", s.error)
    });
    click(cx, "アセットアロケーション設定");
    click(cx, "現金の基本配分（%）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("20");
    cx.run_until_parked();
    view.read_with(cx, |s, _| assert!(s.error.is_empty()));
    let previous = cx.debug_bounds("計算して確認").unwrap().center();
    click(cx, "計算して確認");
    view.read_with(cx, |s, _| {
        assert!(
            matches!(&s.page,Page::Preview(_,Some(r)) if r.total==1040000),
            "{}",
            s.error
        )
    });
    assert!(!cx.debug_bounds("履歴に保存").unwrap().contains(&previous));
    cx.simulate_click(previous, gpui::Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |s, _| {
        assert!(matches!(s.page, Page::Preview(..)) && s.history.is_empty())
    });
    click(cx, "入力に戻る");
    view.read_with(cx, |s, cx| {
        assert_eq!(s.form.read(cx).unwrap().data.cash, 240000)
    });

    click(cx, "保有資産");
    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("99999200000");
    click(cx, "計算して確認");
    assert!(cx.debug_bounds("差額 海の株式").is_some());
    click(cx, "入力に戻る");
    click(cx, "現金残高（円）");
    cx.simulate_resize(gpui::size(px(720.), px(600.)));
    cx.run_until_parked();
    click(cx, "▸ 価格・ATHを編集");
    click(cx, "現金残高（円）");
    for _ in 0..10 {
        cx.simulate_keystrokes("tab");
    }
    view.read_with(cx, |s, _| assert!(s.form.scroll.offset().y < px(0.)));
    cx.simulate_resize(gpui::size(px(1100.), px(800.)));
    view.update(cx, |s, cx| {
        s.form = Form::new(Some(&sample()), cx);
        s.form.products.truncate(1);
        s.form.products[0].expanded = true;
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "商品名");
    view.update(cx, |s, _| s.form.products[0].price_owner.clear());
    cx.simulate_keystrokes("cmd-a");
    for letter in ["A", "B", "C"] {
        cx.simulate_input(letter);
        cx.run_until_parked();
    }
    view.read_with(cx, |s, _| {
        assert!(s.form.products[0].price_owner.is_empty())
    });
    click(cx, "▾ 価格を閉じる");
    view.read_with(cx, |s, _| assert_eq!(s.form.products[0].price_owner, "ABC"));
    click(cx, "商品名");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("XYZ");
    view.read_with(cx, |s, cx| assert!(s.form.products[0].renamed_quote(cx)));
}

#[cfg(test)]
#[gpui::test]
fn sensitivity_drag(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton::Left, size};
    let (view, cx) = cx.add_window_view(|_, cx| Dashboard {
        history: vec![],
        form: Form::new(Some(&sample()), cx),
        page: Page::Edit,
        error: String::new(),
        state: Session::default(),
    });
    cx.simulate_resize(size(px(1120.), px(1500.)));
    cx.run_until_parked();
    let begin = cx.debug_bounds("感応度 0 0.5").unwrap().center();
    let end = cx.debug_bounds("感応度 0 2").unwrap().center();
    cx.simulate_mouse_down(begin, Left, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |s, _| {
        assert_eq!(s.form.assets[0].sensitivity, Sensitivity::Half)
    });
    cx.simulate_mouse_move(end, Left, Modifiers::default());
    cx.simulate_mouse_up(end, Left, Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let input = s.form.read(cx).unwrap();
        assert_eq!(input.plan.assets[1].sensitivity, Sensitivity::Two);
        assert!(!s.form.assets[0].dragging);
        assert_eq!(s.form.assets[1].sensitivity, Sensitivity::One);
        assert!(input.calculate(today()).unwrap().rows[1].target > 552525);
    });
}

#[test]
fn partial_allocations_show_the_gap() {
    assert_eq!(allocation_status(11000, true), "超過 10.00% 未確定あり");
    assert_eq!(allocation_status(9200, true), "不足 8.00% 未確定あり");
    assert!(!allocation_status(FULL, true).contains("設定済み"));
}

#[cfg(test)]
#[gpui::test]
fn refresh_keeps_draft_but_never_rebases_it(cx: &mut gpui::TestAppContext) {
    fn entry(revision: usize, cash: u64) -> Entry {
        let mut input = sample();
        input.data.cash = cash;
        Entry {
            snapshot: Snapshot {
                version: 2,
                revision,
                previous: String::new(),
                saved_at: 0,
                as_of: today().to_string(),
                report: Some(input.calculate(today()).unwrap()),
                input,
            },
            checksum: revision.to_string(),
        }
    }
    let (view, cx) = cx.add_window_view(|_, cx| {
        let form = Form::new(Some(&sample()), cx);
        let original = form.values(cx);
        let mut s = Dashboard {
            history: vec![entry(1, 200000)],
            form,
            page: Page::Edit,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        };
        let mut draft = sample();
        draft.data.cash = 230000;
        s.form = Form::new(Some(&draft), cx);
        assert!(s.history[0].snapshot.report.as_ref().unwrap().rows[2].trade < 0);
        s.apply_records(
            Default::default(),
            vec![entry(1, 200000), entry(2, 340000)],
            cx,
        );
        s.navigate(3, cx);
        s
    });
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert!(s.state.conflict);
        assert!(s.draft(cx).is_err());
        assert_eq!(s.form.read(cx).unwrap().data.cash, 230000);
        assert!(
            s.history
                .last()
                .unwrap()
                .snapshot
                .report
                .as_ref()
                .unwrap()
                .rows[2]
                .trade
                > 0
        );
    });
}

#[cfg(test)]
#[gpui::test]
fn calculate_and_save_never_overlap(cx: &mut gpui::TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| {
        let form = Form::new(Some(&sample()), cx);
        let original = form.values(cx);
        Dashboard {
            history: vec![],
            form,
            page: Page::Holdings,
            error: String::new(),
            state: Session {
                original,
                holdings: true,
                ..Default::default()
            },
        }
    });
    for width in [640., 720., 900., 1100., 1380.] {
        cx.simulate_resize(gpui::size(px(width), px(780.)));
        cx.run_until_parked();
        let calculate = cx.debug_bounds("計算して確認").unwrap();
        cx.simulate_click(calculate.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let save = cx.debug_bounds("履歴に保存").unwrap();
        assert!(
            !save.intersects(&calculate),
            "width {width}: {save:?} {calculate:?}"
        );
        let back = cx.debug_bounds("入力に戻る").unwrap().center();
        cx.simulate_click(back, gpui::Modifiers::default());
        cx.run_until_parked();
    }
}

#[cfg(test)]
#[gpui::test]
fn minimum_stays_visible_when_curves_toggle(cx: &mut gpui::TestAppContext) {
    let mut i = sample();
    for n in 3..=6 {
        let mut a = i.plan.assets[1].clone();
        a.name = format!("資産{n}");
        let mut p = i.plan.products[0].clone();
        p.asset = a.name.clone();
        p.name = format!("商品{n}");
        let mut value = i.data.positions[0].clone();
        value.product = p.name.clone();
        i.plan.assets.push(a);
        i.plan.products.push(p);
        i.data.positions.push(value)
    }
    for a in &mut i.plan.assets {
        a.base_bp = FULL / 7
    }
    i.plan.assets[0].base_bp += FULL % 7;
    i.plan.assets[4].cap_bp = 2000;
    i.plan.assets[4].minimum_yen = 60000;
    for (w, h) in [(640., 600.), (1100., 780.)] {
        let (view, cx) = cx.add_window_view(|_, cx| {
            crate::field::bind(cx);
            Dashboard {
                history: vec![],
                form: Form::new(Some(&i), cx),
                page: Page::Edit,
                error: String::new(),
                state: Session::default(),
            }
        });
        cx.simulate_resize(gpui::size(px(w), px(h)));
        cx.run_until_parked();
        view.update(cx, |s, cx| {
            let b = s.form.asset_minimum_bounds(3, cx);
            let scroll = &s.form.scroll;
            scroll.set_offset(gpui::point(
                px(0.),
                scroll.bounds().center().y - b.center().y,
            ));
            cx.notify()
        });
        cx.run_until_parked();
        let p = view.read_with(cx, |s, cx| s.form.asset_minimum_bounds(3, cx).center());
        cx.simulate_click(p, Default::default());
        cx.simulate_keystrokes("cmd-a");
        for amount in ["600001", "60000", "600001"] {
            cx.simulate_input(amount);
            cx.run_until_parked();
            view.read_with(cx, |s, cx| {
                let b = s.form.asset_minimum_bounds(3, cx);
                assert_eq!(s.form.assets[3].text(3, cx), amount);
                assert!(
                    s.form.scroll.bounds().contains(&b.center()),
                    "{w} {amount} {b:?}"
                );
                assert_eq!(s.draft(cx).unwrap().1.is_some(), amount == "60000");
            });
            cx.simulate_keystrokes("cmd-a");
        }
        let button = cx.debug_bounds("計算して確認").unwrap().center();
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("未算出の理由").unwrap().bottom() < px(h));
        assert!(cx.debug_bounds("差額 現金").is_none());
    }
}

#[cfg(test)]
#[gpui::test]
fn minimum_stays_visible_without_prices(cx: &mut gpui::TestAppContext) {
    let mut i = sample();
    i.data.positions[0].quote = None;
    i.plan.assets[2].minimum_yen = 30_000;
    i.plan.assets[2].cap_bp = 3000;
    for (w, h) in [(640., 600.), (1100., 780.)] {
        let (view, cx) = cx.add_window_view(|_, cx| {
            crate::field::bind(cx);
            let form = Form::new(Some(&i), cx);
            let original = form.values(cx);
            Dashboard {
                history: vec![],
                form,
                page: Page::Start,
                error: String::new(),
                state: Session {
                    original,
                    ..Default::default()
                },
            }
        });
        cx.simulate_resize(gpui::size(px(w), px(h)));
        cx.run_until_parked();
        let menu = cx
            .debug_bounds("アセットアロケーション設定")
            .unwrap()
            .center();
        cx.simulate_click(menu, Default::default());
        cx.run_until_parked();
        for _ in 0..21 {
            cx.simulate_keystrokes("tab")
        }
        cx.simulate_keystrokes("end");
        for (key, expected) in [
            ("1", "300001"),
            ("2", "3000012"),
            ("backspace", "300001"),
            ("backspace", "30000"),
        ] {
            if key == "backspace" {
                cx.simulate_keystrokes(key)
            } else {
                cx.simulate_input(key)
            }
            cx.run_until_parked();
            view.read_with(cx, |s, cx| {
                let b = s.form.asset_minimum_bounds(1, cx);
                let viewport = s.form.scroll.bounds();
                assert!(
                    b.top() >= viewport.top() && b.bottom() <= viewport.bottom(),
                    "{w} {b:?} {viewport:?}"
                );
                assert!(!s.state.showing_curves);
                assert_eq!(s.form.assets[1].text(3, cx), expected);
                assert_eq!(
                    s.draft(cx).unwrap().0.minimum_error().is_some(),
                    s.form.assets[1].text(3, cx) != "30000"
                );
            });
        }
        view.read_with(cx, |s, cx| {
            assert_eq!(s.form.assets[1].text(3, cx), "30000")
        });
    }
}
