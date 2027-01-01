use crate::form::{Form, percent};
use alloc_tilt::*;
use anyhow::Result;
use gpui::{App, Context, Div, SharedString, Window, div, prelude::*, px, relative, rgb};

const FORMULA: &str = "逆数配分　基本配分 × (最高値 ÷ 現在値) の感応度乗を重みに、全体を100%にします。現金は倍率1。上限を超えた資産を上限に固定し、残りを比例配分します。";
enum Page {
    Unavailable,
    Edit,
    Holdings,
    Settings,
    Rebalance,
    Preview(Box<Input>, Report),
    Detail(usize),
    History,
    Start,
}
pub struct Dashboard {
    demo: bool,
    history: Vec<Entry>,
    form: Form,
    page: Page,
    error: String,
    state: Session,
}
#[derive(Default)]
struct Session {
    path: std::path::PathBuf,
    folder_input: Option<gpui::Entity<crate::field::TextInput>>,
    pending: Option<std::path::PathBuf>,
    notice: String,
    help: bool,
    holdings: bool,
    original: Vec<String>,
    conflict: bool,
    validating: bool,
    discard: bool,
    read_failed: bool,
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
        std::cmp::Ordering::Equal if incomplete => String::new(),
        std::cmp::Ordering::Equal => "設定済み".into(),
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
fn button(
    label: impl Into<SharedString>,
    cx: &mut Context<Dashboard>,
    action: impl Fn(&mut Dashboard, &mut Context<Dashboard>) -> Result<()> + 'static,
) -> impl IntoElement {
    let label = label.into();
    div()
        .id(label.clone())
        .debug_selector(|| label.to_string())
        .cursor_pointer()
        .px_4()
        .py_2()
        .rounded_md()
        .bg(rgb(0x116c63))
        .hover(|v| v.bg(rgb(0x084e49)))
        .text_color(rgb(0xffffff))
        .child(label)
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            if event.click_count() > 1 {
                return;
            }
            this.error.clear();
            this.state.validating = false;
            if let Err(e) = action(this, cx) {
                this.error = format!("{e:#}")
            }
            cx.notify();
        }))
}
impl Dashboard {
    pub fn new(demo: bool, cx: &mut App) -> Self {
        let mut this = Self {
            demo,
            history: vec![],
            form: Form::new(None, cx),
            page: Page::Start,
            error: String::new(),
            state: Session::default(),
        };
        if let Err(e) = this.reload(cx) {
            this.page = Page::Unavailable;
            this.error = format!("{e:#}")
        }
        this
    }
    fn reload(&mut self, cx: &mut App) -> Result<()> {
        self.switch(self.demo, cx)
    }
    fn switch(&mut self, demo: bool, cx: &mut App) -> Result<()> {
        let store = Store::open(demo)?;
        let history = store.load()?;
        self.demo = demo;
        self.history = history;
        self.form = Form::new(self.history.last().map(|e| &e.snapshot.input), cx);
        self.state = Session {
            path: store.path().to_owned(),
            original: self.form.values(cx),
            ..Default::default()
        };
        self.page = Page::Start;
        Ok(())
    }
    fn current_store(&self) -> Result<Store> {
        let store = Store::open(self.demo)?;
        anyhow::ensure!(
            store.path() == self.state.path,
            "保存先が変更されました。再読み込みしてください"
        );
        Ok(store)
    }
    fn draft(&self, cx: &App) -> Result<(Input, Report)> {
        anyhow::ensure!(
            !self.state.conflict,
            "下書きの作成後に履歴が変わりました。最新の記録から入力し直してください"
        );
        let input = self.form.read(cx)?;
        input.check_update(self.history.last())?;
        let report = input.calculate(today())?;
        Ok((input, report))
    }
    fn allocation_panel(&self, cx: &App, report: Option<&Report>) -> Div {
        let allocations = self.form.allocations(cx);
        let sum: u64 = allocations.iter().filter_map(|(_, v)| *v).sum();
        let incomplete = allocations.iter().any(|(_, v)| v.is_none());
        let status = allocation_status(sum, incomplete);
        let mut bars = stack()
            .flex_shrink_1()
            .min_h_0()
            .id("allocations")
            .overflow_y_scroll();
        for (n, (name, bp)) in allocations.into_iter().enumerate() {
            let label = bp
                .map(|v| format!("{}%", percent(v)))
                .unwrap_or_else(|| "未確定".into());
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_shrink_0()
                .child(div().child(format!("{name}　{label}")))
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
                                .bg(rgb(0x116c63))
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
            .child(title("基本配分"))
            .child(
                div()
                    .debug_selector(|| format!("合計 {}", percent(sum)))
                    .text_color(rgb(if sum == FULL && !incomplete {
                        0x096e63
                    } else {
                        0xa23d24
                    }))
                    .child(format!("合計 {}%　{status}", percent(sum))),
            )
            .child(bars)
    }
    fn slider(&self, n: usize, cx: &mut Context<Self>) -> Div {
        use gpui::{MouseButton, MouseMoveEvent};
        let selected = self.form.assets[n].sensitivity;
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
                                    .size(px(if active { 18. } else { 9. }))
                                    .rounded_full()
                                    .bg(rgb(if active { 0x087467 } else { 0x789696 })),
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
        stack().gap_1().child(format!("下落への感応度　{:.1}",f64::from(selected))).child(track)
            .when(self.state.help,|d|d.child(muted("0 は自分の下落を反映せず、1 は逆数、2 は逆数の2乗です。他の資産の下落でも配分は変わります。")))
    }
    fn edit(&self, cx: &mut Context<Self>, preview: &Option<(Input, Report)>) -> Div {
        let legacy = self.form.strategy.legacy();
        let account = card()
            .child(title("現金と基本配分"))
            .when(legacy || self.state.help, |d| {
                d.child(muted(if legacy {
                    "旧方式・段階別　原資は「現金」または資産名です。"
                } else {
                    FORMULA
                }))
            })
            .child(muted("合計 100%　／　日付 YYYY-MM-DD"))
            .child(muted(if legacy {
                "上限と原資名は必須です。上限は基本配分以上にします。"
            } else {
                "上限は基本配分以上、空欄は制限なし。"
            }))
            .child(self.form.account.render([
                "現金残高（円）",
                "残高・数量の確認日",
                "保有状況の取得元",
                "現金の基本配分（%）",
                if legacy { "上乗せの原資" } else { "" },
                if legacy {
                    ""
                } else {
                    "現金の上限（%・任意）"
                },
            ]));
        let mut view = stack()
            .child(account)
            .child(title("資産と指数"))
            .child(muted(
                "現在値・最高値は同じ尺度の整数。現在値の日付は入力日です。",
            ));
        if legacy {
            view=view.child(muted("旧方式の例　10=2, 20=5 は10%下落で2ポイント、20%下落で合計5ポイント追加。原資にする資産の段階別ルールは空欄にします。"))
                .child(line().child(button("逆数配分に切り替えて試算",cx,|s,_|{s.form.strategy=Strategy::Inverse; Ok(())})))
                .child(muted("切り替えると段階と原資を外し、設定済みの上限を使います。保存するまでは変更を破棄できます。"));
        }
        for (n, f) in self.form.assets.iter().enumerate() {
            view = view.child(
                card()
                    .child(line().child(title(format!("資産 {}", n + 1))).child(button(
                        format!("資産 {} を外す", n + 1),
                        cx,
                        move |s, _| {
                            s.form.assets.remove(n);
                            Ok(())
                        },
                    )))
                    .child(f.render([
                        "資産名",
                        "指数名・価格の種類・尺度",
                        "基本配分（%）",
                        if legacy {
                            "配分上限（%）"
                        } else {
                            "配分上限（%・任意）"
                        },
                        "現在値",
                        "現在値の取得元",
                        "過去最高値（ATH）",
                        "最高値の日付",
                        "最高値の取得元",
                        if legacy {
                            "段階別ルール（下落率%=上乗せポイント）"
                        } else {
                            ""
                        },
                    ]))
                    .child(muted(price_day("現在値", f.price_date(4, cx))))
                    .when(!legacy, |d| d.child(self.slider(n, cx)))
                    .when(!legacy, |d| match preview {
                        Some((i, r)) => d.child(crate::chart::plot(i, n + 1, &r.rows[n + 1])),
                        None => d.child(muted("保有資産まで入力すると曲線を表示します。")),
                    }),
            )
        }
        let add = button("＋ 資産を追加", cx, |s, cx| {
            s.form.add_asset(cx);
            Ok(())
        });
        view.child(line().child(add).child(button("保有資産へ →", cx, |s, cx| {
            s.navigate(2, cx);
            Ok(())
        })))
    }
    fn holdings(&self, cx: &mut Context<Self>) -> Div {
        let mut view = stack().child(muted(
            "基準価額の日付は入力日です。1万口あたりなら基準口数は 10000。",
        ));
        for (n, f) in self.form.products.iter().enumerate() {
            let selected = self
                .form
                .asset_name(f.selected, cx)
                .unwrap_or_else(|| "未選択".into());
            let mut picker = line().child(format!("所属資産　{selected}")).child(button(
                format!("商品 {} の所属を選択", n + 1),
                cx,
                move |s, _| {
                    for (index, p) in s.form.products.iter_mut().enumerate() {
                        p.picking = index == n && !p.picking;
                    }
                    Ok(())
                },
            ));
            if f.picking {
                let mut options = 0;
                for (index, a) in self.form.assets.iter().enumerate() {
                    let id = a.id();
                    let name = a.text(0, cx);
                    if name.trim().is_empty() {
                        continue;
                    }
                    options += 1;
                    picker = picker.child(button(
                        format!("資産 {}　{name}", index + 1),
                        cx,
                        move |s, _| {
                            let p = &mut s.form.products[n];
                            p.selected = Some(id);
                            p.picking = false;
                            Ok(())
                        },
                    ));
                }
                if options == 0 {
                    picker = picker.child("先に資産名を入力してください")
                }
            }
            view = view.child(
                card()
                    .child(line().child(title(format!("商品 {}", n + 1))).child(button(
                        format!("商品 {} を外す", n + 1),
                        cx,
                        move |s, _| {
                            s.form.products.remove(n);
                            Ok(())
                        },
                    )))
                    .child(f.render([
                        "商品名",
                        "基準口数",
                        "保有数量（口）",
                        "基準価額（円）",
                        "基準価額の取得元",
                    ]))
                    .child(muted(price_day("基準価額", f.price_date(3, cx))))
                    .child(picker),
            )
        }
        view.child(line().child(button("＋ 商品を追加", cx, |s, cx| {
            s.form.add_product(cx);
            Ok(())
        })))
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
fn detail(i: &Input, r: &Report, narrow: bool) -> Div {
    let mut body = stack();
    if i.calculate(today()).is_err() {
        body = body.child(
            div()
                .text_color(rgb(0xa23d24))
                .child("古いデータを含む記録です。売買の判断前にデータを更新してください。"),
        )
    }
    body = body.child(
        card()
            .child(muted(format!(
                "総資産額　　保有確認日 {}　／　{}",
                i.data.date, i.data.source
            )))
            .child(
                div()
                    .text_3xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(money(r.total)),
            )
            .child(if i.plan.strategy.legacy() {
                format!(
                    "旧方式・原資　{}　　上限適用後の希望 +{} pt　　実際の上乗せ +{} pt　{}",
                    i.plan.funding,
                    percent(r.requested_bp),
                    percent(r.funded_bp),
                    if r.funded_bp < r.requested_bp {
                        "原資不足のため比例配分"
                    } else {
                        ""
                    }
                )
            } else {
                format!(
                    "逆数配分　現金は{}",
                    crate::chart::cap_text(i.plan.assets[0].cap_bp, &r.rows[0])
                )
            }),
    );
    let stacked = narrow || r.total >= 100_000_000_000;
    let widths = [162., 145., 86., 86., 86., 145., 194.];
    let cells = |values: [String; 7], head: bool| {
        line()
            .min_w(px(widths.iter().sum::<f32>() + 24.))
            .gap_1()
            .children(
                values
                    .into_iter()
                    .zip(widths)
                    .enumerate()
                    .map(|(n, (v, w))| {
                        div()
                            .w(px(w))
                            .text_color(rgb(if head {
                                0x526971
                            } else if n == 6 {
                                0x096e63
                            } else {
                                0x17323a
                            }))
                            .when(n != 0, |d| d.text_right())
                            .child(v)
                    }),
            )
    };
    let mut table = card().when(!stacked, |t| {
        t.child(cells(
            [
                "資産",
                "保有額",
                "現在",
                "基本",
                "動的",
                "目標額",
                "差額の目安",
            ]
            .map(String::from),
            true,
        ))
    });
    for row in &r.rows {
        let action = trade_text(row);
        if stacked {
            table = table.child(
                stack()
                    .border_t_1()
                    .border_color(rgb(0xe2ebea))
                    .pt_3()
                    .child(title(row.asset.clone()))
                    .child(
                        div()
                            .debug_selector(|| format!("差額 {}", row.asset))
                            .text_color(rgb(0x096e63))
                            .child(format!("差額の目安　{action}")),
                    )
                    .child(
                        line()
                            .child(format!("保有額　{}", money(row.value)))
                            .child(format!("目標額　{}", money(row.target))),
                    )
                    .child(
                        line()
                            .child(format!("現在　{}%", percent(row.current_bp)))
                            .child(format!("基本　{}%", percent(row.base_bp)))
                            .child(format!("動的　{}%", percent(row.target_bp))),
                    ),
            );
            continue;
        }
        table = table.child(
            div()
                .border_t_1()
                .border_color(rgb(0xe2ebea))
                .pt_3()
                .child(cells(
                    [
                        row.asset.clone(),
                        money(row.value),
                        percent(row.current_bp) + "%",
                        percent(row.base_bp) + "%",
                        percent(row.target_bp) + "%",
                        money(row.target),
                        action,
                    ],
                    false,
                )),
        );
    }
    body=body.child(table).child(title("計算の根拠")).child(muted("差額は目標額から保有額を引いた金額です。手数料・税は含みません。注文はご自身で行ってください。"));
    for (n, (a, row)) in i.plan.assets.iter().zip(&r.rows).enumerate() {
        let Some(m) = i.data.markets.iter().find(|m| m.asset == a.name) else {
            continue;
        };
        let rule = row.matched.as_ref().map_or_else(
            || "該当なし".into(),
            |s| format!("{}% 以上 → +{} pt", percent(s.drop_bp), percent(s.add_bp)),
        );
        let mut block = if i.plan.strategy.legacy() {
            card()
                .child(title(format!(
                    "{}　　下落率 {}%　　配分上限 {}%",
                    a.name,
                    percent(row.drop_bp),
                    percent(a.cap_bp)
                )))
                .child(format!(
                    "{}　　適用段階　{}　　上限適用後 +{} pt　　配分変化 {:+.2} pt",
                    a.index,
                    rule,
                    percent(row.requested_bp),
                    (row.target_bp as f64 - row.base_bp as f64) / 100.
                ))
                .child(muted(format!(
                    "全ルール　{}",
                    if a.steps.is_empty() {
                        "なし".into()
                    } else {
                        a.steps
                            .iter()
                            .map(|s| format!("{}% → +{} pt", percent(s.drop_bp), percent(s.add_bp)))
                            .collect::<Vec<_>>()
                            .join("　")
                    }
                )))
        } else {
            card()
                .child(title(a.name.clone()))
                .child(format!(
                    "{}　基本 {}% × ({} ÷ {}) ^ {:.1}（倍率 {}）",
                    a.index,
                    percent(a.base_bp),
                    m.ath,
                    m.price,
                    f64::from(a.sensitivity),
                    a.sensitivity.display_multiplier(m.ath, m.price)
                ))
                .child(crate::chart::plot(i, n, row))
        }
        .child(muted(format!(
            "現在値 {}（{}・{}）　／　過去最高値 {}（{}・{}）",
            m.price, m.date, m.source, m.ath, m.ath_date, m.ath_source
        )));
        for p in i.plan.products.iter().filter(|p| p.asset == a.name) {
            let h = i
                .data
                .holdings
                .iter()
                .find(|h| h.product == p.name)
                .unwrap();
            block = block.child(format!(
                "{}　{} 口 × {} ÷ {} 口（{}・{}）",
                p.name,
                h.quantity,
                money(h.nav),
                p.unit,
                h.date,
                h.source
            ))
        }
        body = body.child(block)
    }
    body
}
const LABELS: [&str; 8] = [
    "ダッシュボード",
    "アセットアロケーション設定",
    "保有資産",
    "リバランス",
    "履歴",
    "設定",
    "保存前の確認",
    "読み込みエラー",
];
fn trade_text(row: &Row) -> String {
    let trade = match (row.asset == CASH, row.trade.signum()) {
        (_, 0) => return "売買不要".into(),
        (true, 1) => "増加",
        (true, _) => "減少",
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
        let store = Store::open(self.demo)?;
        let history = store.load()?;
        self.apply_records(store.path().to_owned(), history, cx);
        Ok(())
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
        self.error.clear();
        self.state.discard = false;
        self.state.read_failed = false;
        if !matches!(n, 1 | 2)
            && !self.state.path.as_os_str().is_empty()
            && let Err(e) = self.refresh_records(cx)
        {
            self.error = format!("読み込みに失敗しました。{e:#}");
            self.state.read_failed = true;
        }
        self.state.folder_input = None;
        self.state.pending = None;
        self.state.notice.clear();
        if n == 1 || n == 2 {
            self.state.holdings = n == 2;
            self.form.scroll.set_offset(Default::default());
        }
        self.page = match n {
            0 => Page::Start,
            1 => Page::Edit,
            2 => Page::Holdings,
            3 => Page::Rebalance,
            4 => Page::History,
            _ => Page::Settings,
        };
    }
    fn overview(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.history.last().unwrap().snapshot;
        let r = &s.report;
        let sum = |sign| {
            r.rows
                .iter()
                .filter(|row| row.asset != CASH && row.trade.signum() == sign)
                .map(|row| row.trade.unsigned_abs())
                .sum()
        };
        let mut view = stack();
        if s.input.calculate(today()).is_err() {
            view = view.child(
                div()
                    .text_color(rgb(0xa23d24))
                    .child("古い記録です。売買の判断前にデータを更新してください。"),
            );
        }
        let metric = |label: &'static str, value| {
            stack()
                .gap_1()
                .child(muted(label))
                .child(title(money(value)))
        };
        view = view.child(
            card()
                .child(muted(format!(
                    "総資産　保有確認日 {}　保存済み #{}",
                    s.input.data.date, s.revision
                )))
                .child(
                    line()
                        .gap_6()
                        .child(
                            div()
                                .text_3xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(money(r.total)),
                        )
                        .child(metric("買い増しの目安", sum(1)))
                        .child(metric("売却の目安", sum(-1)))
                        .child(button("リバランスへ →", cx, |s, cx| {
                            s.navigate(3, cx);
                            Ok(())
                        })),
                ),
        );
        let mut allocation = card().child(
            line()
                .child(title("資産配分"))
                .child(div().text_color(rgb(0x4068ae)).child("━ 現在"))
                .child(div().text_color(rgb(0x096e63)).child("━ 動的目標")),
        );
        for row in &r.rows {
            allocation = allocation.child(
                stack()
                    .gap_1()
                    .child(
                        line()
                            .justify_between()
                            .child(row.asset.clone())
                            .child(format!(
                                "{}% → {}%",
                                percent(row.current_bp),
                                percent(row.target_bp)
                            )),
                    )
                    .child(bar(row.current_bp, 0x527cc1))
                    .child(bar(row.target_bp, 0x118377)),
            );
        }
        let mut trend = card()
            .child(title("総資産の推移"))
            .child(muted("直近 6 件まで・新しい順"));
        let recent = self.history.iter().rev().take(6);
        let max = recent
            .clone()
            .map(|e| e.snapshot.report.total)
            .max()
            .unwrap()
            .max(1);
        for e in recent {
            let snap = &e.snapshot;
            trend = trend.child(
                stack()
                    .gap_1()
                    .child(
                        line()
                            .justify_between()
                            .child(muted(format!("{}　#{}", snap.as_of, snap.revision)))
                            .child(money(snap.report.total)),
                    )
                    .child(bar(
                        (u128::from(snap.report.total) * 10000 / u128::from(max)) as u64,
                        0x118377,
                    )),
            );
        }
        view.child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .child(allocation.flex_1().min_w(px(275.)))
                .child(trend.flex_1().min_w(px(275.))),
        )
    }
    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let mut view = card()
            .child(title("履歴の保存先"))
            .child(muted("現在のフォルダ"))
            .child(self.state.path.display().to_string())
            .child(format!(
                "保存済み {} 件をコピーします。元の履歴と編集中の下書きは残ります。",
                self.history.len()
            ))
            .child(muted("切替後は GUI と CLI の両方が新しい場所を使います。"));
        if let Some(path) = &self.state.pending {
            view = view
                .child(muted("新規作成するフォルダ"))
                .child(path.join(Store::folder(self.demo)).display().to_string())
                .child(muted("この場所に専用フォルダを新規作成します。既存のフォルダは使えません。"))
                .pt_6()
                .child(
                    line()
                        .child(button("キャンセル", cx, |s, _| {
                            s.state.pending = None;
                            Ok(())
                        }))
                        .mt_5().child(button("コピーして切り替える", cx, |s, _| {
                            let Some(path) = s.state.pending.take() else {
                                return Ok(());
                            };
                            let result=s.current_store()?.relocate(&path,&s.history);
                            // Publication can succeed even if the final sync fails.
                            let store=Store::open(s.demo)?;
                            if result.is_err() && s.state.path!=store.path(){
                                s.state.path=store.path().to_owned();
                                anyhow::bail!("保存先が変わりました。保存前に履歴と現在のフォルダを確認してください");
                            }
                            let next=result?;
                            s.state.path=store.path().to_owned();
                            anyhow::ensure!(s.state.path==next && store.load()?==s.history,"切替後に履歴が変わりました。再読み込みしてください");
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
        let compact = window.viewport_size().width < px(900.);
        let narrow = window.viewport_size().width < px(1250.);
        let dirty = self.state.conflict || self.form.values(cx) != self.state.original;
        let editing = matches!(self.page, Page::Edit | Page::Holdings);
        let preview = if editing {
            let result = self.draft(cx);
            if self.state.validating {
                self.error = result
                    .as_ref()
                    .err()
                    .map(|e| format!("{e:#}"))
                    .unwrap_or_default();
            }
            result.ok()
        } else {
            None
        };
        let active = match self.page {
            Page::Start => 0,
            Page::Edit => 1,
            Page::Holdings => 2,
            Page::Rebalance => 3,
            Page::History | Page::Detail(_) => 4,
            Page::Settings => 5,
            Page::Preview(..) => 6,
            Page::Unavailable => 7,
        };
        let mut nav = line()
            .child(title(LABELS[active]).when(editing, |t| t.min_w(px(140.)).flex_shrink_0()));
        if dirty {
            nav = nav.child(div().text_color(rgb(0x994114)).child("下書きあり"));
        }
        let (key, body) = match &self.page {
            _ if self.state.read_failed => (
                9,
                card()
                    .child(title("保存済みの記録を確認できません"))
                    .child(button("再試行", cx, move |s, cx| {
                        s.navigate(active, cx);
                        Ok(())
                    })),
            ),
            Page::Settings => (7, self.settings(cx)),
            Page::Rebalance if !self.history.is_empty() => {
                let s = &self.history.last().unwrap().snapshot;
                nav = nav.child(muted(format!("保存済み #{}　発注なし", s.revision)));
                (8, detail(&s.input, &s.report, narrow))
            }
            Page::Start if !self.history.is_empty() => {
                if !dirty {
                    nav = nav.child(button("再読み込み", cx, |s, cx| s.reload(cx)));
                }
                (0, self.overview(cx))
            }
            Page::Unavailable => {
                let panel=card().child(title("履歴を読み込めません"))
                    .child("保存先と権限を確認してください。破損時はバックアップからフォルダ全体を復元してください。")
                    .child(line().child(button("再読み込み",cx,|s,cx|s.reload(cx))));
                (5, panel)
            }
            Page::Start | Page::Rebalance | Page::History if self.history.is_empty() => {
                let mut start = card()
                    .p_6()
                    .child(title("保存済みの記録はありません"))
                    .child(muted(
                        "基本配分と保有資産を入力し、計算結果を履歴に保存してください。",
                    ))
                    .child(line().child(button(
                        "アセットアロケーション設定へ",
                        cx,
                        |s, cx| {
                            s.navigate(1, cx);
                            Ok(())
                        },
                    )));
                if !dirty {
                    nav = nav.child(button("再読み込み", cx, |s, cx| s.reload(cx)));
                    start = start.child(line().child(if self.demo {
                        button("架空の設定を試す", cx, |s, cx| {
                            s.form = Form::new(Some(&sample()), cx);
                            s.navigate(1, cx);
                            Ok(())
                        })
                        .into_any_element()
                    } else {
                        button("架空データで試す", cx, |s, cx| s.switch(true, cx))
                            .into_any_element()
                    }));
                }
                (0, start)
            }
            Page::Start | Page::Rebalance => unreachable!(),
            Page::Edit | Page::Holdings => {
                nav = nav
                    .child(button("計算して確認", cx, |s, cx| {
                        s.state.discard = false;
                        s.state.validating = true;
                        let (input, report) = s.draft(cx)?;
                        s.state.validating = false;
                        s.page = Page::Preview(Box::new(input), report);
                        Ok(())
                    }))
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
                    .when(active == 1, |d| {
                        d.child(button("？ 計算方法", cx, |s, _| {
                            s.state.help = !s.state.help;
                            Ok(())
                        }))
                    });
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
                            if let Err(err) = s
                                .current_store()
                                .and_then(|store| store.save(s.history.last(), *i.clone()))
                            {
                                s.navigate(0, cx);
                                if !s.state.read_failed && !s.state.conflict {
                                    return Err(err);
                                }
                                return Ok(());
                            }
                            s.reload(cx)?
                        }
                        Ok(())
                    }))
                    .child(nav)
                    .child(muted("発注なし"))
                    .child(button("入力に戻る", cx, |s, _| {
                        s.page = if s.state.holdings {
                            Page::Holdings
                        } else {
                            Page::Edit
                        };
                        Ok(())
                    }))
                    .when(!self.error.is_empty(), |bar| {
                        bar.child(button("変更を破棄して再読み込み", cx, |s, cx| s.reload(cx)))
                    });
                (2, detail(i, r, narrow))
            }
            Page::Detail(n) => {
                let s = &self.history[*n].snapshot;
                nav = nav
                    .child(button("履歴一覧", cx, |s, cx| {
                        s.navigate(4, cx);
                        Ok(())
                    }))
                    .child(format!("{}　記録 #{}", s.as_of, s.revision));
                (3, detail(&s.input, &s.report, narrow))
            }
            Page::History => {
                if !dirty {
                    nav = nav.child(button("再読み込み", cx, |s, cx| s.reload(cx)));
                }
                let max = self
                    .history
                    .iter()
                    .map(|e| e.snapshot.report.total)
                    .max()
                    .unwrap();
                let mut view = card()
                    .child(title("総資産の推移"))
                    .child(muted("日付から当時の配分と売買額を確認できます。"));
                for (n, e) in self.history.iter().enumerate().rev() {
                    let snap = &e.snapshot;
                    view = view.child(
                        line()
                            .child(button(
                                format!("{}　#{}", snap.as_of, n + 1),
                                cx,
                                move |s, _| {
                                    s.page = Page::Detail(n);
                                    Ok(())
                                },
                            ))
                            .child(
                                div().flex_1().bg(rgb(0xe3edeb)).rounded_md().child(
                                    div()
                                        .h(px(16.))
                                        .rounded_md()
                                        .bg(rgb(0x239988))
                                        .w(relative(snap.report.total as f32 / max as f32)),
                                ),
                            )
                            .child(money(snap.report.total)),
                    )
                }
                (4, view)
            }
        };
        let mut side = stack()
            .w(px(if compact { 136. } else { 238. }))
            .h_full()
            .bg(rgb(0x14373e))
            .text_color(rgb(0xffffff))
            .p_2()
            .gap_1()
            .child(
                div()
                    .p_3()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Alloc Tilt"),
            )
            .child(
                div()
                    .px_3()
                    .pb_3()
                    .text_sm()
                    .text_color(rgb(0x8be5d4))
                    .child(if self.demo {
                        "架空データ"
                    } else {
                        "通常モード"
                    }),
            );
        if active != 7 {
            for (n, label) in LABELS.iter().take(6).enumerate() {
                let label = *label;
                let selected =
                    active == n || active == 6 && n == if self.state.holdings { 2 } else { 1 };
                side = side.child(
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
                            d.bg(rgb(0x21665f)).font_weight(gpui::FontWeight::BOLD)
                        })
                        .hover(|d| d.bg(rgb(0x23565b)))
                        .child(
                            div()
                                .w(px(16.))
                                .flex_shrink_0()
                                .text_color(rgb(0x92e8d9))
                                .child(["◫", "◉", "◇", "⇄", "◷", "⚙︎"][n]),
                        )
                        .child(div().flex_1().min_w_0().child(label))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.navigate(n, cx);
                            cx.notify()
                        })),
                );
            }
        }
        if self.demo && (!dirty || active == 7) {
            side = side.child(button("通常モードへ", cx, |s, cx| {
                s.switch(false, cx)
            }));
        }
        div()
            .size_full()
            .flex()
            .bg(rgb(0xf2f6f6))
            .text_color(rgb(0x17323a))
            .text_size(px(15.))
            .child(side.id("sidebar").overflow_y_scroll())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(nav.p_4().flex_shrink_0())
                    .when(self.state.conflict,|d|d.child(div().p_2().bg(rgb(0xffe9dc)).text_color(rgb(0x8a341f)).child("履歴または保存先が変わりました。下書きは保存できません。「保有資産」で変更を破棄し、入力し直してください。")))
                    .when(!self.error.is_empty(), |d| {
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
                            .when(window.viewport_size().width < px(1080.) && key == 1, |d| {
                                d.child(
                                    self.allocation_panel(cx, preview.as_ref().map(|(_, r)| r))
                                        .h(px(174.))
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
                                    .when(editing, |d| {
                                        d.track_scroll(&self.form.scroll)
                                            .on_action(cx.listener(
                                                |s, _: &crate::field::Tab, w, cx| {
                                                    w.focus_next(cx);
                                                    s.form.reveal_focus(w, cx);
                                                    cx.notify()
                                                },
                                            ))
                                            .on_action(cx.listener(
                                                |s, _: &crate::field::Prev, w, cx| {
                                                    w.focus_prev(cx);
                                                    s.form.reveal_focus(w, cx);
                                                    cx.notify()
                                                },
                                            ))
                                    })
                                    .child(div().p_5().child(body)),
                            )
                            .when(window.viewport_size().width >= px(1080.) && key == 1, |d| {
                                d.child(
                                    self.allocation_panel(cx, preview.as_ref().map(|(_, r)| r))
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
fn operation_flow(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        Dashboard {
            demo: true,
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
        if matches!(label, "現金残高（円）" | "現金の基本配分（%）") {
            p.y = b.bottom() - px(12.);
        }
        cx.simulate_click(p, gpui::Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_resize(gpui::size(px(1100.), px(800.)));
    cx.run_until_parked();
    click(cx, "リバランス");
    assert!(cx.debug_bounds("アセットアロケーション設定へ").is_some());
    click(cx, "架空の設定を試す");
    click(cx, "保有資産");
    click(cx, "商品 1 の所属を選択");
    click(cx, "資産 1　海の株式");
    for label in [
        "履歴",
        "設定",
        "ダッシュボード",
        "アセットアロケーション設定",
    ] {
        click(cx, label);
        view.read_with(cx, |s, cx| {
            assert_eq!(s.draft(cx).unwrap().1.total, 1_000_000)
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
    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("x");
    click(cx, "計算して確認");
    view.read_with(cx, |s, _| {
        assert!(matches!(s.page, Page::Edit), "{}", s.error);
        assert_eq!(s.error, "現金は0以上の整数です");
    });
    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("240000");
    cx.run_until_parked();
    view.read_with(cx, |s, _| {
        assert!(s.error.contains("合計を100%"), "{}", s.error)
    });
    click(cx, "現金の基本配分（%）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("20");
    cx.run_until_parked();
    view.read_with(cx, |s, _| assert!(s.error.is_empty()));
    let previous = cx.debug_bounds("計算して確認").unwrap().center();
    click(cx, "計算して確認");
    view.read_with(cx, |s, _| {
        assert!(
            matches!(&s.page,Page::Preview(_,r) if r.total==1040000),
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

    click(cx, "現金残高（円）");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("99999200000");
    click(cx, "計算して確認");
    assert!(cx.debug_bounds("差額 海の株式").is_some());
    click(cx, "入力に戻る");
    click(cx, "現金残高（円）");
    for _ in 0..28 {
        cx.simulate_keystrokes("tab");
    }
    view.read_with(cx, |s, _| assert!(s.form.scroll.offset().y < px(0.)));
}

#[cfg(test)]
#[gpui::test]
fn sensitivity_drag(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton::Left, size};
    let (view, cx) = cx.add_window_view(|_, cx| Dashboard {
        demo: true,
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
                report: input.calculate(today()).unwrap(),
                input,
            },
            checksum: revision.to_string(),
        }
    }
    let (view, cx) = cx.add_window_view(|_, cx| {
        let form = Form::new(Some(&sample()), cx);
        let original = form.values(cx);
        let mut s = Dashboard {
            demo: true,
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
        assert_eq!(s.history[0].snapshot.report.rows[2].trade, -24913);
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
        assert_eq!(
            s.history.last().unwrap().snapshot.report.rows[2].trade,
            13599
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
            demo: false,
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
