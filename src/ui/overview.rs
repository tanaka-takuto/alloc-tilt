use super::*;

pub(super) const GAP_HINT: &str = "動的目標から現在の配分を引いた差です。丸めで増減の方向が円の差と異なるときは、目標額との差を円で示します。";
struct Tip(String);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(288.))
            .p_2()
            .rounded_md()
            .text_sm()
            .bg(rgb(0x1c4143))
            .text_color(rgb(0xffffff))
            .child(self.0.clone())
    }
}

pub(super) fn tip(text: String) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

fn difference(row: &Row) -> String {
    let (current, target) = (row.current_bp, row.target_bp);
    let sign = match row.target.cmp(&row.value) {
        std::cmp::Ordering::Greater => "+",
        std::cmp::Ordering::Less => "−",
        std::cmp::Ordering::Equal => "",
    };
    // Ratios and yen are apportioned independently. Avoid suggesting the opposite direction.
    if target.cmp(&current) != row.target.cmp(&row.value) {
        return format!(
            "丸めあり　目標差 {sign}{}",
            money(row.target.abs_diff(row.value))
        );
    }
    format!("{sign}{} pt", percent(target.abs_diff(current)))
}

pub(super) fn comparison(n: usize, row: &Row, asset: &Asset, full: bool) -> Div {
    let label = asset_label(n, &row.asset);
    let gap = difference(row);
    stack()
        .debug_selector(move || format!("比較 {n}"))
        .gap_1()
        .child(
            div()
                .id(("comparison-name", n))
                .font_weight(gpui::FontWeight::BOLD)
                .when(!full, |d| d.truncate())
                .child(label.clone())
                .tooltip(tip(label)),
        )
        .child(
            line()
                .gap_1()
                .justify_between()
                .text_sm()
                .child(format!(
                    "{}% → {}%",
                    percent(row.current_bp),
                    percent(row.target_bp)
                ))
                .child(
                    div()
                        .id(("comparison-gap", n))
                        .rounded_md()
                        .px_2()
                        .bg(rgb(0xe3f2ef))
                        .text_color(rgb(0x095a51))
                        .child(gap)
                        .tooltip(tip(GAP_HINT.into())),
                ),
        )
        .child(graphs::bullet(n, row))
        .when(asset.minimum_yen > 0, |d| {
            d.child(minimum_label(asset, Some(row.value)))
        })
        .when_some(row.tolerance.as_ref(), |d, t| d.child(tolerance::status(t)))
}

#[test]
fn gap_uses_displayed_percentages_in_percentage_points() {
    let mut row = sample().calculate(today()).unwrap().rows.remove(0);
    for (current, target, label) in [
        (5500, 5200, "−3.00 pt"),
        (0, 1, "+0.01 pt"),
        (FULL, FULL, "0.00 pt"),
    ] {
        row.current_bp = current;
        row.target_bp = target;
        row.value = current;
        row.target = target;
        assert_eq!(difference(&row), label);
    }
    row.value += 1;
    assert_eq!(difference(&row), "丸めあり　目標差 −1 円");
}

#[test]
fn rounding_can_reverse_the_displayed_direction() {
    let mut input = sample();
    input.data.cash = 200030;
    for (position, value) in input.data.positions.iter_mut().zip([500040, 299930]) {
        position.value = value;
        let quote = position.quote.as_mut().unwrap();
        quote.peak.as_mut().unwrap().nav = quote.nav;
    }
    input.plan.assets[1].tolerance_bp = Some(0);
    input.plan.schedule = Some(Schedule {
        first_yen: 0,
        points: vec![AllocationPoint {
            total_yen: 2000000,
            allocations: input
                .plan
                .assets
                .iter()
                .zip([1999, 5001, 3000])
                .map(|(a, base_bp)| Allocation {
                    asset: a.name.clone(),
                    base_bp,
                })
                .collect(),
        }],
    });
    let report = input.calculate(today()).unwrap();
    let row = &report.rows[1];
    assert_eq!((row.current_bp, row.target_bp), (5001, 5000));
    assert_eq!(row.tolerance.as_ref().unwrap().gap_yen, 10);
    assert_eq!(difference(row), "丸めあり　目標差 +10 円");
}

#[cfg(test)]
#[gpui::test]
fn shortcuts_retain_draft(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        Dashboard {
            history: vec![],
            form: Form::new(Some(&sample()), cx),
            page: Page::Start,
            error: String::new(),
            state: Session::default(),
        }
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    assert!(cx.debug_bounds("現金の基本配分（%）").is_some());
    let values = view.read_with(cx, |s, cx| s.form.values(cx));
    cx.simulate_keystrokes("cmd-3");
    cx.run_until_parked();
    assert!(cx.debug_bounds("現金残高（円）").is_some());
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert!(matches!(s.page, Page::Start));
        assert_eq!(values, s.form.values(cx));
    });
}

#[cfg(test)]
#[gpui::test]
fn dashboard_and_input_actions_fit_both_window_sizes(cx: &mut gpui::TestAppContext) {
    for (width, height) in [(640., 600.), (1100., 780.)] {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let form = Form::new(None, cx);
            let original = form.values(cx);
            Dashboard {
                form,
                history: vec![],
                page: Page::Start,
                error: String::new(),
                state: Session {
                    original,
                    ..Default::default()
                },
            }
        });
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        let visible = |cx: &mut gpui::VisualTestContext, label: &'static str| {
            let bounds = cx.debug_bounds(label).unwrap();
            assert!(
                bounds.right() <= px(width) && bounds.bottom() <= px(height),
                "{label} {bounds:?}"
            );
        };
        visible(cx, "アセットアロケーション設定へ");
        view.update(cx, |s, cx| {
            let mut input = sample();
            let name = "非常に長い資産名".repeat(12);
            input.plan.assets[1].name = name.clone();
            input.plan.products[0].asset = name;
            s.form = Form::new(Some(&input), cx);
            s.state.original = s.form.values(cx);
            s.history = vec![Entry {
                snapshot: Snapshot {
                    version: 4,
                    revision: 1,
                    previous: String::new(),
                    saved_at: 0,
                    as_of: today().to_string(),
                    report: Some(input.calculate(today()).unwrap()),
                    input,
                },
                checksum: "1".into(),
            }];
            cx.notify();
        });
        cx.run_until_parked();
        visible(cx, "比較 0");
        visible(cx, "保有資産へ →");
        cx.simulate_keystrokes("cmd-2");
        cx.run_until_parked();
        visible(cx, "保有資産へ →");
        let p = cx.debug_bounds("保有資産へ →").unwrap().center();
        cx.simulate_click(p, Default::default());
        cx.run_until_parked();
        visible(cx, "現金残高（円）");
        visible(cx, "計算して確認");
    }
}

#[cfg(test)]
#[gpui::test]
fn shortcuts_keep_focus_visible_and_respect_selection(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton::Left, point, size};
    enum Case {
        Schedule,
        Quote,
        Drag,
    }
    for case in [Case::Schedule, Case::Quote, Case::Drag] {
        let (v, cx) = cx.add_window_view(|_, cx| {
            crate::field::bind(cx);
            let mut input = sample();
            if matches!(case, Case::Schedule) {
                input.data = Data::absent();
                input.plan.products.clear();
                for a in input.plan.assets.iter_mut().skip(1) {
                    a.name = format!("{}{}", a.name, "長".repeat(88));
                }
            }
            let mut form = Form::new(Some(&input), cx);
            let original = form.values(cx);
            if matches!(case, Case::Schedule) {
                form.add_point(cx);
            }
            Dashboard {
                form,
                history: vec![],
                page: Page::Start,
                error: String::new(),
                state: Session {
                    original,
                    ..Default::default()
                },
            }
        });
        cx.simulate_resize(if matches!(case, Case::Schedule) {
            size(px(640.), px(600.))
        } else {
            size(px(1100.), px(1800.))
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(if matches!(case, Case::Schedule) {
            "cmd-2"
        } else {
            "cmd-3"
        });
        cx.run_until_parked();
        if matches!(case, Case::Schedule) {
            let b = cx.debug_bounds("現金の基本配分（%）").unwrap();
            v.read_with(cx, |s, _| {
                assert!(
                    s.form
                        .scroll
                        .bounds()
                        .contains(&point(b.center().x, b.bottom() - px(17.)))
                )
            });
            cx.simulate_input("9");
            cx.run_until_parked();
            v.read_with(cx, |s, cx| assert_eq!(s.form.account.text(3, cx), "920.00"));
        } else if matches!(case, Case::Quote) {
            for label in ["価格操作 1", "基準価額（円）", "価格操作 1"] {
                let b = cx.debug_bounds(label).unwrap();
                cx.simulate_click(
                    point(b.center().x, b.bottom() - px(14.)),
                    Default::default(),
                );
                cx.run_until_parked();
            }
            cx.simulate_keystrokes("cmd-2");
            cx.run_until_parked();
            v.read_with(cx, |s, _| {
                assert!(matches!(s.page, Page::Edit) && !s.form.products[0].expanded)
            });
        } else {
            let b = cx.debug_bounds("現金残高（円）").unwrap();
            let p = point(b.left() + px(6.), b.bottom() - px(17.));
            cx.simulate_mouse_down(p, Left, Default::default());
            cx.run_until_parked();
            cx.simulate_keystrokes("cmd-2");
            cx.run_until_parked();
            v.read_with(cx, |s, _| assert!(matches!(s.page, Page::Holdings)));
            cx.simulate_mouse_up(p, Left, Default::default());
            cx.run_until_parked();
            cx.simulate_keystrokes("cmd-3");
            cx.run_until_parked();
            cx.simulate_mouse_move(point(b.right() - px(10.), p.y), None, Default::default());
            cx.run_until_parked();
            cx.simulate_input("9");
            cx.run_until_parked();
            v.read_with(cx, |s, cx| {
                assert_eq!(s.form.account.text(0, cx), "9200000")
            });
        }
    }
}

#[cfg(test)]
#[gpui::test]
fn typing_first_name_keeps_the_field_on_screen(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let form = Form::new(None, cx);
        let original = form.values(cx);
        Dashboard {
            form,
            history: vec![],
            page: Page::Start,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(700.), px(600.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    cx.simulate_input("20");
    cx.run_until_parked();
    for _ in 0..7 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
    }
    for letter in ["A", "B"] {
        cx.simulate_input(letter);
        cx.run_until_parked();
        let b = cx.debug_bounds("資産名").unwrap();
        view.read_with(cx, |s, _| {
            assert!(
                s.form
                    .scroll
                    .bounds()
                    .contains(&gpui::point(b.center().x, b.bottom() - px(17.)))
            )
        });
    }
    view.read_with(cx, |s, cx| assert_eq!(s.form.assets[0].text(0, cx), "AB"));
}

#[cfg(test)]
#[gpui::test]
fn trend_keeps_missing_valuations_and_excludes_settings(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let input = sample();
        let form = Form::new(Some(&input), cx);
        let original = form.values(cx);
        let mut settings = input.clone();
        settings.data = Data::absent();
        settings.plan.products.clear();
        let history = [settings, input]
            .into_iter()
            .enumerate()
            .map(|(n, input)| Entry {
                snapshot: Snapshot {
                    version: 4,
                    revision: n + 1,
                    previous: String::new(),
                    saved_at: n as i64,
                    as_of: today().to_string(),
                    report: input.calculate(today()).ok(),
                    input,
                },
                checksum: n.to_string(),
            })
            .collect();
        let days = [Some(1000), None]
            .into_iter()
            .enumerate()
            .map(|(n, yen)| Day {
                date: (today() - time::Duration::days(2 - n as i64)).to_string(),
                values: vec![
                    Valuation {
                        asset: CASH.into(),
                        product: None,
                        yen: Some(1),
                    },
                    Valuation {
                        asset: "森の債券".into(),
                        product: None,
                        yen,
                    },
                ],
            })
            .collect();
        let batches = vec![Batch {
            version: 1,
            previous: String::new(),
            saved_at: 0,
            days,
        }];
        Dashboard {
            form,
            history,
            page: Page::Start,
            error: String::new(),
            state: Session {
                original,
                batches,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(1100.), px(780.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("推移点 3").is_none());
    let c = cx.debug_bounds("構成リング").unwrap().center();
    cx.simulate_mouse_move(c + gpui::point(px(52.), px(0.)), None, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |s, _| assert!(s.state.ring_asset.is_some()));
    for label in ["内訳 1", "比較 1", "推移点 1", "内訳 1", "推移点 2"] {
        let p = cx.debug_bounds(label).unwrap().center();
        cx.simulate_mouse_move(p, None, Default::default());
        cx.run_until_parked();
        view.read_with(cx, |s, _| match label {
            "推移点 1" => assert_eq!(s.state.hover_point, Some(1)),
            "内訳 1" | "比較 1" => assert_eq!(s.state.hover_asset, Some(1)),
            _ => {
                assert_eq!(s.state.hover_asset, None);
                assert_eq!(s.state.hover_point, Some(2));
            }
        });
    }
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-/");
    cx.run_until_parked();
    cx.simulate_keystrokes("pagedown");
    cx.run_until_parked();
    view.read_with(cx, |s, _| {
        assert!(s.state.show_names);
        assert!(s.state.dashboard_scroll.offset().y < px(0.));
    });
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.simulate_keystrokes("cmd-.");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert!(cx.reduce_motion());
        assert!(s.state.show_names);
        assert!(matches!(s.page, Page::Start));
    });
    for k in ["tab", "tab", "tab", "tab", "tab", "tab", "enter"] {
        if k == "enter" {
            let button = cx.debug_bounds("リバランスへ →").unwrap();
            view.read_with(cx, |s, _| {
                let bounds = s.state.dashboard_scroll.bounds();
                assert!(button.top() >= bounds.top() && button.bottom() <= bounds.bottom());
            });
        }
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
    }
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    view.read_with(cx, |s, _| assert!(matches!(s.page, Page::Rebalance)));
    for k in ["tab", "pagedown"] {
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
    }
    view.read_with(cx, |s, _| {
        assert!(s.state.dashboard_scroll.offset().y < px(0.))
    });
    cx.simulate_keystrokes("cmd-1");
    cx.run_until_parked();
    view.read_with(cx, |s, _| assert!(matches!(s.page, Page::Start)));
}

#[cfg(test)]
#[gpui::test]
fn tab_returns_from_header_to_cash_input(cx: &mut gpui::TestAppContext) {
    let (v, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let form = Form::new(Some(&sample()), cx);
        let original = form.values(cx);
        Dashboard {
            form,
            history: vec![],
            page: Page::Start,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(1100.), px(780.)));
    cx.run_until_parked();
    for k in ["cmd-2", "shift-tab", "tab"] {
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
    }
    cx.simulate_input("9");
    cx.run_until_parked();
    v.read_with(cx, |s, cx| assert_eq!(s.form.account.text(3, cx), "920.00"));
}

#[cfg(test)]
#[gpui::test]
fn quote_clear_route(cx: &mut gpui::TestAppContext) {
    let (v, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let form = Form::new(Some(&sample()), cx);
        let original = form.values(cx);
        Dashboard {
            form,
            history: vec![],
            page: Page::Start,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(1100.), px(1800.)));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-3");
    cx.run_until_parked();
    for label in [
        "価格操作 1",
        "設定操作 1",
        "商品名",
        "基準価額（円）",
        "価格欄を空にする",
    ] {
        let b = cx.debug_bounds(label).unwrap();
        cx.simulate_click(
            gpui::point(b.center().x, b.bottom() - px(14.)),
            Default::default(),
        );
        cx.run_until_parked();
        if label == "商品名" {
            cx.simulate_keystrokes("cmd-a");
            cx.run_until_parked();
            cx.simulate_input("ABC");
            cx.run_until_parked();
        }
    }
    cx.simulate_keystrokes("cmd-2");
    cx.run_until_parked();
    v.read_with(cx, |s, _| assert!(matches!(s.page, Page::Edit)));
}

#[cfg(test)]
#[gpui::test]
fn tab_returns_to_visible_report_input(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut input = sample();
        for n in 0..6 {
            let mut a = input.plan.assets[2].clone();
            a.name = format!("追加資産{n}");
            a.base_bp = 0;
            let mut p = input.plan.products[1].clone();
            p.asset = a.name.clone();
            p.name = format!("商品{n}");
            let mut pos = input.data.positions[1].clone();
            pos.value = 1;
            pos.product = p.name.clone();
            input.data.positions.push(pos);
            input.plan.products.push(p);
            input.plan.assets.push(a);
        }
        let form = Form::new(Some(&input), cx);
        let original = form.values(cx);
        let snapshot = Snapshot {
            version: input.plan.version(),
            revision: 1,
            previous: String::new(),
            as_of: today().to_string(),
            saved_at: 0,
            report: Some(input.calculate(today()).unwrap()),
            input,
        };
        Dashboard {
            history: vec![Entry {
                snapshot,
                checksum: String::new(),
            }],
            form,
            page: Page::Rebalance,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    for label in ["追加資金だけで試算", "追加投資額"] {
        let p = cx.debug_bounds(label).unwrap().center();
        cx.simulate_click(p, Default::default());
        cx.run_until_parked();
    }
    cx.simulate_input("20000");
    cx.run_until_parked();
    for key in ["tab", "pagedown", "shift-tab", "end"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let b = cx.debug_bounds("追加投資額").unwrap();
        view.read_with(cx, |s, _| {
            let bounds = s.state.dashboard_scroll.bounds();
            if key == "pagedown" {
                assert!(b.bottom() < bounds.top());
            } else {
                assert!(b.top() >= bounds.top() && b.bottom() <= bounds.bottom());
            }
        });
    }
    cx.simulate_input("9");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert_eq!(
            s.state.deposit.as_ref().unwrap().read(cx).content.as_ref(),
            "200009"
        );
        assert_eq!(s.form.values(cx), s.state.original);
    });
}
