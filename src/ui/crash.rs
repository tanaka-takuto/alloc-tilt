use super::*;
use crate::field::{TextInput, field};
use gpui::{Entity, Focusable, MouseButton, MouseMoveEvent};

pub(super) struct Crash {
    fields: Vec<(String, Entity<TextInput>)>,
    dragging: Option<usize>,
    pub scroll: gpui::ScrollHandle,
}
impl Crash {
    pub fn new(history: &[Entry], cx: &mut App) -> Self {
        let fields = history
            .last()
            .into_iter()
            .flat_map(|e| &e.snapshot.input.plan.assets)
            .filter(|a| a.name != CASH)
            .map(|a| (a.name.clone(), field("0".into(), cx)))
            .collect();
        Self {
            fields,
            dragging: None,
            scroll: Default::default(),
        }
    }
    pub fn reveal(&self, window: &Window, cx: &App) {
        crate::form::reveal_input(self.fields.iter().map(|(_, f)| f), &self.scroll, window, cx);
    }
    fn rate(f: &Entity<TextInput>, cx: &App) -> Option<u64> {
        crate::form::bp(&f.read(cx).content)
            .ok()
            .filter(|&v| v < FULL)
    }
    pub fn status(&self, w: &Window, cx: &mut Context<Dashboard>) -> Div {
        let invalid = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, (_, f))| Self::rate(f, cx).is_none())
            .min_by_key(|(_, (_, f))| !f.read(cx).focus_handle(cx).is_focused(w));
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_2()
            .rounded_md()
            .text_sm();
        let Some((n, (name, _))) = invalid else {
            return line
                .text_color(rgb(0x526971))
                .child("追加下落率　0〜99.99%（小数第2位まで）");
        };
        div().child(
            line.id("invalid-shock")
                .debug_selector(move || format!("下落率エラー {n}"))
                .bg(rgb(0xffe9dc))
                .text_color(rgb(0x8a341f))
                .cursor_pointer()
                .child(div().flex_shrink_0().child("試算不可"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_ellipsis()
                        .child(format!("{}. {name}", n + 1)),
                )
                .child(div().flex_shrink_0().child("0〜99.99%（小数第2位まで）"))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(rgb(0x096e63))
                        .child("訂正 ↗"),
                )
                .on_click(cx.listener(move |s: &mut Dashboard, _, w, cx| {
                    if let Page::Crash(c) = &s.page {
                        w.focus(&c.fields[n].1.read(cx).focus_handle(cx), cx);
                        c.reveal(w, cx);
                        cx.notify();
                    }
                })),
        )
    }
    fn shocks(&self, cx: &App) -> Result<Vec<Shock>> {
        self.fields
            .iter()
            .map(|(name, f)| {
                let bp = Self::rate(f, cx).ok_or_else(|| {
                    anyhow::anyhow!("{name} は0〜99.99%で入力してください（小数第2位まで）")
                })?;
                Ok(Shock {
                    asset: name.clone(),
                    drop_bp: bp,
                })
            })
            .collect()
    }
    fn set(s: &mut Dashboard, n: usize, bp: u64, w: &mut Window, cx: &mut Context<Dashboard>) {
        if let Page::Crash(state) = &mut s.page {
            state.dragging = Some(n);
            state.fields[n].1 = field(percent(bp), cx);
            w.focus(&state.fields[n].1.read(cx).focus_handle(cx), cx);
            cx.notify()
        }
    }
    fn slider(&self, n: usize, cx: &mut Context<Dashboard>) -> Div {
        let selected = Self::rate(&self.fields[n].1, cx);
        let stop = |s: &mut Dashboard,
                    _: &gpui::MouseUpEvent,
                    _: &mut Window,
                    _: &mut Context<Dashboard>| {
            if let Page::Crash(c) = &mut s.page {
                c.dragging = None
            }
        };
        div().w_full().child(
            div()
                .id(("shock", n))
                .flex()
                .w_full()
                .cursor_pointer()
                .on_mouse_up(MouseButton::Left, cx.listener(stop))
                .on_mouse_up_out(MouseButton::Left, cx.listener(stop))
                .children((0..=20).map(|k| {
                    let bp = (k * 500u64).min(9999);
                    let active = selected.is_some_and(|v| (v + 250) / 500 == k);
                    let color = if selected.is_some_and(|v| bp <= v) {
                        0xb74c25
                    } else {
                        0xdce6e7
                    };
                    div()
                        .flex_1()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .debug_selector(move || format!("下落 {n} {bp}"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, _, w, cx| Self::set(s, n, bp, w, cx)),
                        )
                        .on_mouse_move(cx.listener(
                            move |s: &mut Dashboard, e: &MouseMoveEvent, w, cx| {
                                if matches!(&s.page,Page::Crash(c) if c.dragging==Some(n))
                                    && e.pressed_button == Some(MouseButton::Left)
                                    && selected != Some(bp)
                                {
                                    Self::set(s, n, bp, w, cx)
                                }
                            },
                        ))
                        .child(div().flex_1().h(px(5.)).bg(rgb(color)))
                        .when(active, |d| {
                            d.child(div().size(px(14.)).rounded_full().bg(rgb(0xb74c25)))
                        })
                        .child(div().flex_1().h(px(5.)).bg(rgb(color)))
                })),
        )
    }
    pub fn view(&self, history: &[Entry], narrow: bool, cx: &mut Context<Dashboard>) -> Div {
        let Some(e) = history.last() else {
            return card().child("保有資産を保存すると試算できます");
        };
        let i = &e.snapshot.input;
        let mut controls = card()
            .child(
                line()
                    .child(title("現在からの追加下落率"))
                    .when_some(self.fields.first(), |d, (_, f)| {
                        d.child(crate::form::Hint(
                            f.entity_id(),
                            "0〜99.99%。最高値と現金は固定です。",
                            self.scroll.clone(),
                        ))
                    })
                    .child(div().flex_1())
                    .child(button("↺ リセット", cx, |s, cx| {
                        s.page = Page::Crash(Self::new(&s.history, cx));
                        Ok(())
                    })),
            )
            .child(muted(format!(
                "保存済み #{}　{}　下書きは含みません・保存なし",
                e.snapshot.revision, i.data.date
            )));
        for (n, (name, f)) in self.fields.iter().enumerate() {
            controls = controls.child(
                line()
                    .when(Self::rate(f, cx).is_none(), |d| {
                        d.bg(rgb(0xffe9dc)).rounded_md()
                    })
                    .child(
                        div()
                            .min_w(px(105.))
                            .max_w_full()
                            .child(format!("{}. {name}", n + 1)),
                    )
                    .child(div().flex_1().min_w(px(150.)).child(self.slider(n, cx)))
                    .child(
                        div()
                            .w(px(86.))
                            .debug_selector(move || format!("追加下落率 {n}"))
                            .child(f.clone()),
                    )
                    .child("%"),
            );
        }
        let mut body = stack().child(controls);
        let Ok(shocks) = self.shocks(cx) else {
            return body;
        };
        match i.simulate(today(), &shocks) {
            Err(e) => body.child(warning(format!("{e:#}"))),
            Ok(s) => {
                body = body
                    .child(
                        line()
                            .child(
                                title(format!("損失 {}", money(s.loss_yen)))
                                    .text_color(rgb(0xa43718)),
                            )
                            .child(muted(format!(
                                "総資産　{} → {}",
                                money(s.current.total),
                                money(s.simulated.total)
                            ))),
                    )
                    .child(pair(
                        narrow,
                        summary("現在", &s.current),
                        summary("試算", &s.simulated),
                    ));
                for (n, a) in i.plan.assets.iter().enumerate() {
                    body = body.child(card().child(asset_name_view(n, &a.name)).child(pair(
                        narrow,
                        asset("現在", &s.current, n),
                        asset("試算", &s.simulated, n),
                    )));
                }
                body
            }
        }
    }
}
fn warning(s: String) -> Div {
    div()
        .p_2()
        .rounded_md()
        .bg(rgb(0xffe9dc))
        .text_color(rgb(0x8a341f))
        .child(s)
}
fn pair(narrow: bool, left: Div, right: Div) -> Div {
    if narrow {
        stack().child(left).child(right)
    } else {
        div()
            .flex()
            .gap_3()
            .child(left.flex_1().min_w_0())
            .child(right.flex_1().min_w_0())
    }
}
fn summary(label: &str, o: &Outcome) -> Div {
    let mut d = card()
        .gap_1()
        .child(title(format!("{label}　{}", money(o.total))));
    if let Some(reason) = &o.reason {
        return d.child(warning(reason.clone()));
    }
    if let Some(decision) = o.report.as_ref().and_then(|r| r.rebalance) {
        d = d.child(tolerance::decision(decision));
    }
    if let Some(f) = &o.funding {
        d = d
            .child(format!("買付 {}　売却 {}", money(f.buy), money(f.sell)))
            .child(format!("売却後の必要現金 {}", money(f.required_cash)))
            .child(muted(format!(
                "売却前の不足 {}　売却後の不足 {}",
                money(f.shortfall_before_sales),
                money(f.shortfall_after_sales)
            )));
    }
    d
}
fn asset(label: &str, o: &Outcome, n: usize) -> Div {
    let (_, v, bp, base) = &o.balances[n];
    let mut d = stack()
        .gap_1()
        .child(format!("{label}　{}", money(*v)))
        .child(bar(bp.unwrap_or_default(), 0x53788b))
        .child(muted(format!(
            "保有 {}　基本 {}%",
            bp.map_or("—".into(), |v| format!("{}%", percent(v))),
            percent(*base)
        )));
    if let Some(r) = &o.report {
        let row = &r.rows[n];
        d = d
            .child(bar(row.target_bp, 0x087467))
            .child(format!(
                "目標 {}%　{}",
                percent(row.target_bp),
                money(row.target)
            ))
            .child(div().text_color(rgb(0x096e63)).child(trade_text(row)))
            .when_some(row.tolerance.as_ref(), |d, t| d.child(tolerance::status(t)));
        if row.asset != CASH {
            d = d.child(muted(match o.drawdown_bp[n] {
                None => "保有なし・加重下落率なし".to_owned(),
                Some(bp) => format!("最高値からの加重下落率 {}%", percent(bp)),
            }));
        }
        if row.cap_applied == Some(true) {
            d = d.child(muted("上限適用"))
        }
        if row.shortfall_yen > 0 {
            d = d.child(muted(format!("最低額まで {}", money(row.shortfall_yen))))
        }
    }
    d
}

#[gpui::test]
fn isolated_crash_controls(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton::Left};
    let input = sample();
    let entry = Entry {
        snapshot: Snapshot {
            version: input.plan.version(),
            revision: 1,
            previous: String::new(),
            as_of: today().to_string(),
            saved_at: 0,
            report: Some(input.calculate(today()).unwrap()),
            input: input.clone(),
        },
        checksum: "test".into(),
    };
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut draft = input.clone();
        draft.data.cash += 1234;
        Dashboard {
            history: vec![entry.clone()],
            form: Form::new(Some(&draft), cx),
            page: Page::Holdings,
            error: String::new(),
            state: Session::default(),
        }
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    let before = view.read_with(cx, |s, cx| s.form.values(cx));
    let click = |cx: &mut gpui::VisualTestContext, label: &'static str| {
        let p = cx.debug_bounds(label).unwrap().center();
        cx.simulate_click(p, Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "暴落試算");
    let a = cx.debug_bounds("下落 0 500").unwrap().center();
    let b = cx.debug_bounds("下落 0 3500").unwrap().center();
    cx.simulate_mouse_down(a, Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(b, Left, Modifiers::default());
    cx.simulate_mouse_up(b, Left, Modifiers::default());
    cx.run_until_parked();
    click(cx, "追加下落率 1");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("25.00");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let Page::Crash(c) = &s.page else { panic!() };
        assert_eq!(
            input
                .simulate(today(), &c.shocks(cx).unwrap())
                .unwrap()
                .loss_yen,
            250000
        );
    });
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("100");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let Page::Crash(c) = &s.page else { panic!() };
        assert!(c.shocks(cx).is_err());
    });
    click(cx, "↺ リセット");
    view.read_with(cx, |s, cx| {
        let Page::Crash(c) = &s.page else { panic!() };
        assert!(c.shocks(cx).unwrap().iter().all(|s| s.drop_bp == 0));
        assert_eq!(s.history, [entry]);
        assert_eq!(s.form.values(cx), before);
    });
}

#[gpui::test]
fn tab_reveals_shock_fields(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut input = sample();
        for n in 2..15 {
            let mut a = input.plan.assets[1].clone();
            a.name = format!("架空資産{n}");
            a.base_bp = 0;
            input.plan.assets.push(a);
        }
        let history = vec![Entry {
            snapshot: Snapshot {
                version: input.plan.version(),
                revision: 1,
                previous: String::new(),
                as_of: today().to_string(),
                saved_at: 0,
                report: None,
                input,
            },
            checksum: "sample".into(),
        }];
        Dashboard {
            page: Page::Crash(Crash::new(&history, cx)),
            history,
            form: Form::new(None, cx),
            state: Session::default(),
            error: String::new(),
        }
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    let p = cx.debug_bounds("追加下落率 0").unwrap().center();
    cx.simulate_click(p, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("100");
    cx.run_until_parked();
    assert!(cx.debug_bounds("下落率エラー 0").unwrap().bottom() < px(600.));
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("10");
    cx.run_until_parked();
    for key in ["tab", "shift-tab"] {
        for _ in 0..12 {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
        }
        let n = if key == "tab" { 12 } else { 0 };
        if n == 12 {
            cx.simulate_keystrokes("cmd-a");
            cx.simulate_input("100");
            cx.run_until_parked();
            let warning = cx.debug_bounds("下落率エラー 12").unwrap();
            assert!(
                warning.top() >= px(0.)
                    && warning.bottom() <= px(600.)
                    && warning.right() <= px(640.)
            );
            view.update(cx, |s, cx| {
                let Page::Crash(c) = &s.page else { panic!() };
                c.scroll.set_offset(Default::default());
                cx.notify();
            });
            cx.run_until_parked();
            cx.simulate_click(warning.center(), gpui::Modifiers::default());
            cx.run_until_parked();
            assert!(cx.debug_bounds("追加下落率 12").unwrap().bottom() <= px(600.));
            cx.simulate_keystrokes("cmd-a");
            cx.simulate_input("15");
            cx.run_until_parked();
            assert!(cx.debug_bounds("下落率エラー 12").is_none());
        }
        let viewport = view.read_with(cx, |s, _| {
            let Page::Crash(c) = &s.page else { panic!() };
            c.scroll.bounds()
        });
        let b = cx
            .debug_bounds(if n == 12 {
                "追加下落率 12"
            } else {
                "追加下落率 0"
            })
            .unwrap();
        assert!(
            b.top() >= viewport.top() && b.bottom() <= viewport.bottom(),
            "{b:?} {viewport:?}"
        );
    }

    view.update(cx, |s, cx| {
        let Page::Crash(c) = &s.page else { panic!() };
        c.scroll.set_offset(gpui::point(px(0.), px(-500.)));
        cx.notify();
    });
    cx.run_until_parked();
    let p = cx.debug_bounds("下落 12 3500").unwrap().center();
    cx.simulate_click(p, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("35.4");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let Page::Crash(c) = &s.page else { panic!() };
        let shocks = c.shocks(cx).unwrap();
        assert_eq!(shocks[0].drop_bp, 1000);
        assert_eq!(shocks[12].drop_bp, 3540);
    });
}
