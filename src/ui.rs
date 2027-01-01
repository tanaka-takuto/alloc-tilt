use crate::form::{Form, percent};
use alloc_tilt::*;
use anyhow::Result;
use gpui::{App, Context, Div, SharedString, Window, div, prelude::*, px, relative, rgb};

const FORMULA: &str = "逆数配分　基本配分 × (最高値 ÷ 現在値) の感応度乗を重みに、全体を100%にします。現金は倍率1。上限を超えた資産を上限に固定し、残りを比例配分します。";
enum Page {
    Unavailable,
    Edit,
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
        };
        if let Err(e) = this.reload(cx) {
            this.error = format!("{e:#}")
        }
        this
    }
    fn reload(&mut self, cx: &mut App) -> Result<()> {
        self.switch(self.demo, cx)
    }
    fn switch(&mut self, demo: bool, cx: &mut App) -> Result<()> {
        self.demo = demo;
        self.page = Page::Unavailable;
        self.history = Store::open(demo)?.load()?;
        self.form = Form::new(self.history.last().map(|e| &e.snapshot.input), cx);
        self.page = if self.history.is_empty() {
            Page::Start
        } else {
            Page::Detail(self.history.len() - 1)
        };
        Ok(())
    }
    fn draft(&self, cx: &App) -> Result<(Input, Report)> {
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
            .child(muted("0 は自分の下落を反映せず、1 は逆数、2 は逆数の2乗です。他の資産の下落でも配分は変わります。"))
    }
    fn edit(&self, cx: &mut Context<Self>, preview: &Option<(Input, Report)>) -> Div {
        let legacy = self.form.strategy.legacy();
        let account = card()
            .child(title("1　現金と基本配分"))
            .child(muted(if legacy {
                "旧方式・段階別　原資は「現金」または資産名です。"
            } else {
                FORMULA
            }))
            .child(muted("基本配分を合計100%にします。日付は YYYY-MM-DD。"))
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
        let mut view=stack().child(account).child(title("2　資産と指数"))
            .child(muted("現在値と最高値は同じ尺度の整数で入力します。現在値・基準価額は入力日に自動で日付が付きます。"));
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
                        None => d.child(
                            muted("全項目が有効になると、下落率と動的目標の曲線を表示します。")
                                .h(px(223.)),
                        ),
                    }),
            )
        }
        let add = button("＋ 資産を追加", cx, |s, cx| {
            s.form.add_asset(cx);
            Ok(())
        });
        view = view
            .child(line().child(add))
            .child(title("3　商品と保有数量"))
            .child(muted(
                "登録した資産から所属先を選びます。1万口あたりの基準価額なら基準口数は10000です。",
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
                    "{}　現金は{}",
                    FORMULA,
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
        let trade = match (row.asset == CASH, row.trade.signum()) {
            (_, 0) => "売買不要",
            (true, 1) => "増加",
            (true, _) => "減少",
            (_, 1) => "買い増し",
            _ => "売却",
        };
        let action = if row.trade == 0 {
            trade.into()
        } else {
            format!("{trade} {}", money(row.trade.unsigned_abs()))
        };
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
impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = window.viewport_size().width < px(1020.);
        let preview = if matches!(self.page, Page::Edit) {
            let result = self.draft(cx);
            if !self.error.is_empty() {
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
        let mut nav = line().child(title(if self.demo {
            "Alloc Tilt　／　架空データ"
        } else {
            "Alloc Tilt"
        }));
        let (key, body) = match &self.page {
            Page::Unavailable => (5, card().child(title("履歴を読み込めません")).child("データを保護するため編集を停止しました。保存先を確認し、破損時はバックアップからフォルダ全体を復元してください。").child(line().child(button("再読み込み",cx,|s,cx|s.reload(cx))))),
            Page::Start => {
                let mut start = card()
                    .p_8()
                    .child(title("最初の配分を設定しましょう"))
                    .child("現金と商品を登録し、基本配分と任意の上限を決めます。")
                    .child(muted(FORMULA))
                    .child(muted(
                        "保存する前に目標額と売買差額を確認できます。自動発注は行いません。",
                    ));
                if self.demo {
                    start = start.child(line().child(button(
                        "架空の設定を試す",
                        cx,
                        |s, cx| {
                            s.form = Form::new(Some(&sample()), cx);
                            s.page = Page::Edit;
                            Ok(())
                        },
                    )))
                } else {
                    start = start.child(
                        line()
                            .child(button("設定を始める", cx, |s, _| {
                                s.page = Page::Edit;
                                Ok(())
                            }))
                            .child(button("架空データで試す", cx, |s, cx| {
                                s.switch(true, cx)
                            })),
                    )
                }
                (0, start)
            }
            Page::Edit => {
                nav = nav
                    .child(button("計算して確認", cx, |s, cx| {
                        let (input,report)=s.draft(cx)?;
                        s.page = Page::Preview(Box::new(input), report);
                        Ok(())
                    }))
                    .child(button("変更を破棄して戻る", cx, |s, cx| {
                        s.reload(cx)
                    }))
                    .child("未保存");
                (1, self.edit(cx,&preview))
            }
            Page::Preview(i, r) => {
                nav = nav
                    .child(div().w(px(138.)).child("保存前の確認"))
.child(button("履歴に保存", cx, |s, cx| {
                        if let Page::Preview(i, _) = &s.page {
                            Store::open(s.demo)?.save(s.history.last(), *i.clone())?;
                            s.reload(cx)?
                        }
                        Ok(())
                    }))
                    .child(button("入力に戻る", cx, |s, _| {
                        s.page = Page::Edit;
                        Ok(())
                    }))
                    .when(!self.error.is_empty(),|bar|bar.child(button("変更を破棄して再読み込み",cx,|s,cx|s.reload(cx))))
                    ;
                (2, detail(i, r, narrow))
            }
            Page::Detail(n) => {
                let s = &self.history[*n].snapshot;
                if n + 1 == self.history.len() {
                    nav = nav
                        .child(button("データ・戦略を編集", cx, |s, _| {
                            s.page = Page::Edit;
                            Ok(())
                        }))
                        .child(button("再読み込み", cx, |s, cx| s.reload(cx)))
                } else {
                    nav = nav.child(button("最新に戻る", cx, |s, cx| s.reload(cx)))
                }
                nav = nav
                    .child(button("履歴", cx, |s, _| {
                        s.page = Page::History;
                        Ok(())
                    }))
                    .child(format!("{}　記録 #{}", s.as_of, s.revision));
                (3, detail(&s.input, &s.report, narrow))
            }
            Page::History => {
                nav = nav.child(button("最新に戻る", cx, |s, cx| s.reload(cx)));
                let max = self
                    .history
                    .iter()
                    .map(|e| e.snapshot.report.total)
                    .max()
                    .unwrap();
                let mut view = card().child(title("総資産額の推移")).child(muted(
                    "新しい順に表示しています。日付を選ぶと当時の配分と売買額を確認できます。",
                ));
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
        if self.demo && !matches!(self.page, Page::Edit | Page::Preview(..)) {
            nav = nav.child(button("通常モードへ", cx, |s, cx| {
                s.switch(false, cx)
            }))
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xf2f6f6))
            .text_color(rgb(0x17323a))
            .text_size(px(15.))
            .child(
                nav.p_4()
                    .flex_shrink_0()
                    .bg(rgb(0x14373e))
                    .text_color(rgb(0xffffff)),
            )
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
                    .when(narrow, |d| d.flex_col())
                    .when(narrow && key == 1, |d| {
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
                            .when(key == 1, |d| {
                                d.track_scroll(&self.form.scroll)
                                    .on_action(cx.listener(|s, _: &crate::field::Tab, w, cx| {
                                        w.focus_next(cx);
                                        s.form.reveal_focus(w, cx);
                                        cx.notify()
                                    }))
                                    .on_action(cx.listener(|s, _: &crate::field::Prev, w, cx| {
                                        w.focus_prev(cx);
                                        s.form.reveal_focus(w, cx);
                                        cx.notify()
                                    }))
                            })
                            .child(div().p_5().child(body)),
                    )
                    .when(!narrow && key == 1, |d| {
                        d.child(
                            self.allocation_panel(cx, preview.as_ref().map(|(_, r)| r))
                                .w(px(290.))
                                .my_5()
                                .mr_5(),
                        )
                    }),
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
    click(cx, "架空の設定を試す");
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
