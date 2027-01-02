use super::*;
use crate::form::{Fields, Hint};

#[derive(IntoElement)]
struct Control(
    SharedString,
    gpui::Stateful<Div>,
    gpui::WeakEntity<Dashboard>,
);
impl RenderOnce for Control {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state(format!("hold-control-{}", self.0), cx, |_, cx| {
            (
                cx.focus_handle().tab_stop(true),
                std::cell::Cell::new(false),
            )
        });
        let (focus, was) = state.read(cx);
        let focused = focus.is_focused(w);
        let reveal = !was.replace(focused) && focused;
        div()
            .max_w_full()
            .child(
                self.1
                    .track_focus(focus)
                    .focus_visible(|d| d.bg(rgb(0x214978)).text_color(rgb(0xffffff))),
            )
            .when(reveal, |d| {
                d.on_children_prepainted(move |bounds, w, cx| {
                    let Some(b) = bounds.first() else { return };
                    let Some(view) = self.2.upgrade() else { return };
                    let scroll = view.read(cx).form.scroll.clone();
                    let viewport = scroll.bounds();
                    let dy = (viewport.top() + px(10.) - b.top()).max(px(0.))
                        + (viewport.bottom() - px(10.) - b.bottom()).min(px(0.));
                    if dy != px(0.) {
                        w.on_next_frame(move |w, _| {
                            scroll.set_offset(scroll.offset() + gpui::point(px(0.), dy));
                            w.refresh()
                        });
                        w.request_animation_frame()
                    }
                })
            })
    }
}
fn control(
    label: impl Into<SharedString>,
    cx: &mut Context<Dashboard>,
    action: impl Fn(&mut Dashboard, &mut Context<Dashboard>) -> Result<()> + 'static,
) -> Control {
    let label = label.into();
    Control(label.clone(), button(label, cx, action), cx.weak_entity())
}

fn sprout(color: u32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |b, _, w, _| {
            let mut path = gpui::PathBuilder::stroke(px(1.6));
            let p = |x, y| gpui::point(b.left() + px(x), b.top() + px(y));
            path.move_to(p(2., 32.));
            path.curve_to(p(49., 32.), p(25., 26.));
            path.move_to(p(25., 29.));
            path.curve_to(p(31., 11.), p(24., 19.));
            path.move_to(p(26., 20.));
            path.curve_to(p(43., 4.), p(26., 5.));
            path.curve_to(p(26., 20.), p(41., 19.));
            path.move_to(p(25., 24.));
            path.curve_to(p(8., 10.), p(24., 11.));
            path.curve_to(p(25., 24.), p(10., 24.));
            if let Ok(path) = path.build() {
                w.paint_path(path, rgb(color))
            }
        },
    )
    .w(px(52.))
    .h(px(36.))
}

#[cfg(test)]
#[gpui::test]
fn enter_follows_visible_amounts_and_respects_composition(cx: &mut gpui::TestAppContext) {
    use gpui::EntityInputHandler;
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut form = Form::new(Some(&sample()), cx);
        for n in 0..16 {
            form.add_product(form.assets[0].id(), cx);
            let p = form.products.last_mut().unwrap();
            p.managing = false;
            p.creating = false;
            p.inputs[0].update(cx, |v, _| {
                v.content = format!("{n}{}", "長い商品名".repeat(18)).into()
            });
            p.inputs[1].update(cx, |v, _| v.content = "1".into());
        }
        Dashboard {
            history: vec![],
            form,
            page: Page::Start,
            error: String::new(),
            state: Session::default(),
        }
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    for key in ["cmd-3", "cmd-1", "cmd-3"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
    }
    view.read_with(cx, |s, _| assert!(matches!(s.page, Page::Holdings)));
    for _ in 0..4 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked()
    }
    cx.simulate_input("300000");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert_eq!(s.form.products[0].text(1, cx), "300000")
    });
    for _ in 0..4 {
        cx.simulate_keystrokes("shift-tab");
        cx.run_until_parked()
    }
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("￥１，２３４ 円".into()))
    });
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| assert_eq!(s.form.account.text(0, cx), "1234"));
    cx.simulate_keystrokes("left");
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| assert_eq!(s.form.account.text(0, cx), "1234"));
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("42".into())));
    cx.simulate_keystrokes("end shift-left shift-left cmd-v");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| assert_eq!(s.form.account.text(0, cx), "1242"));
    for digits in [" 42 ", "４２\r\n", "\t42\n", "　４２　"] {
        cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(digits.into())));
        cx.simulate_keystrokes("end shift-left shift-left cmd-v");
        cx.run_until_parked();
        view.read_with(cx, |s, cx| assert_eq!(s.form.account.text(0, cx), "1242"));
    }
    let cash = view.read_with(cx, |s, _| s.form.account.inputs[0].clone());
    cx.update(|w, cx| {
        cash.update(cx, |f, cx| {
            f.replace_and_mark_text_in_range(Some(0..4), "１２３", Some(3..3), w, cx)
        });
        assert!(!view.update(cx, |s, cx| s.form.advance(w, cx)));
        cash.update(cx, |f, cx| f.replace_text_in_range(None, "１２３", w, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("￥１，２３４ 円".into()))
    });
    cx.simulate_keystrokes("cmd-v");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert_eq!(s.form.account.text(0, cx), "123");
        assert_eq!(s.form.products[0].text(1, cx), "1234");
        assert_eq!(s.form.draft_total(cx), Some(301373));
    });
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("９\r\n".into())));
    cx.simulate_keystrokes("end shift-left cmd-v");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert_eq!(s.form.products[0].text(1, cx), "1239")
    });
    for _ in 0..17 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_input("77");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let p = &s.form.products[1];
        assert_eq!(p.text(1, cx), "77");
        assert!(
            s.form
                .scroll
                .bounds()
                .contains(&p.inputs[1].read(cx).last_bounds.unwrap().center())
        );
    });
}

#[cfg(test)]
#[gpui::test]
fn price_review_opens_the_changed_field_in_small_windows(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut input = sample();
        let entry = |revision: usize, input: Input| Entry {
            checksum: revision.to_string(),
            snapshot: Snapshot {
                version: 4,
                revision,
                previous: String::new(),
                as_of: today().to_string(),
                saved_at: 0,
                report: None,
                input,
            },
        };
        input.data.positions[0]
            .quote
            .as_mut()
            .unwrap()
            .peak
            .as_mut()
            .unwrap()
            .date
            .clear();
        let first = entry(1, input.clone());
        input.data.positions[0].quote.as_mut().unwrap().nav = 11000;
        let form = Form::new(Some(&input), cx);
        let original = form.values(cx);
        Dashboard {
            history: vec![first, entry(2, input)],
            form,
            page: Page::Holdings,
            error: String::new(),
            state: Session {
                original,
                ..Default::default()
            },
        }
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    let b = cx
        .debug_bounds("変更 基準価額 1・海の株式ファンド")
        .unwrap();
    cx.simulate_click(b.center(), Default::default());
    cx.run_until_parked();
    view.update(cx, |s, cx| {
        s.form.products[0].inputs[5].update(cx, |v, _| {
            v.content = (today() - time::Duration::days(5)).to_string().into()
        });
        cx.notify()
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("変更 基準価額 1・海の株式ファンド")
            .is_some()
    );
    assert!(
        cx.debug_bounds("編集中 最高値日 1・海の株式ファンド")
            .is_some()
    );
    cx.simulate_input("9876");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let p = &s.form.products[0];
        assert!(p.expanded);
        assert_eq!(p.text(2, cx), "9876");
        assert_eq!(p.text(1, cx), "500000");
        assert!(
            s.form
                .scroll
                .bounds()
                .contains(&p.inputs[2].read(cx).last_bounds.unwrap().center())
        );
    });
    let b = cx.debug_bounds("価格を元に戻す").unwrap();
    cx.simulate_click(b.center(), Default::default());
    cx.run_until_parked();
    cx.simulate_input("9875");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        assert_eq!(s.form.account.text(0, cx), "200000");
        assert_eq!(s.form.products[0].text(2, cx), "9875");
    });
}

#[cfg(test)]
#[gpui::test]
fn add_by_keyboard(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut form = Form::new(Some(&sample()), cx);
        form.products.clear();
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
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    for k in ["cmd-3", "tab", "tab", "tab", "enter"] {
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
    }
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    cx.simulate_input("テスト商品");
    cx.run_until_parked();
    view.read_with(cx, |s, cx| {
        let row = &s.form.products[0];
        assert_eq!(row.text(0, cx), "テスト商品");
        assert_eq!(row.text(1, cx), "");
        assert_eq!(s.form.draft_total(cx), None);
        assert_eq!(s.holding_sum(row.selected.unwrap(), cx), None);
        assert!(s.product_error(0, cx).is_some());
    });
}

fn update_label(f: &Fields<7>, q: &Quote, cx: &App) -> Option<String> {
    let old = f.text(4, cx).parse().ok()?;
    (q.nav > old).then(|| {
        format!(
            "最高値を更新　{} → {}　{}",
            money(old),
            money(q.nav),
            q.date
        )
    })
}

fn price_line(q: &Quote, color: u32) -> Div {
    let mut row = line()
        .gap_2()
        .text_sm()
        .text_color(rgb(0x46636b))
        .child(format!("基準価額 {}", money(q.nav)));
    if let Some(p) = &q.peak {
        let ratio = q.nav as f32 / p.nav as f32;
        row = row
            .child(
                div()
                    .w(px(74.))
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(0xe0eaed))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative(ratio))
                            .bg(rgb(color)),
                    ),
            )
            .child(format!("最高値 {}", money(p.nav)))
            .child(if q.nav == p.nav {
                "最高値と同額".into()
            } else {
                format!(
                    "−{}%",
                    percent(((p.nav - q.nav) as u128 * 10000 / p.nav as u128) as u64)
                )
            })
            .when(!p.date.is_empty(), |d| {
                d.child(div().text_xs().child(format!("最高値日 {}", p.date)))
            });
    } else {
        row = row.child("最高値は未登録")
    }
    row
}

impl Dashboard {
    pub(super) fn product_error(&self, n: usize, cx: &App) -> Option<String> {
        let p = self.form.products.get(n)?;
        let name = p.text(0, cx);
        if name.trim().is_empty() {
            return Some("商品名を入力してください".into());
        }
        if self
            .form
            .products
            .iter()
            .enumerate()
            .any(|(j, p)| j != n && name_key(&p.text(0, cx)) == name_key(&name))
        {
            return Some("同じ商品名がすでにあります".into());
        }
        if p.creating && !p.text(1, cx).parse::<u64>().is_ok_and(|v| v <= MAX) {
            return Some("評価額を入力してください".into());
        }
        None
    }
    pub(super) fn peak_updates(&self, cx: &App) -> Vec<String> {
        self.form
            .products
            .iter()
            .filter_map(|p| {
                let q = p.quote(&self.form.account.text(1, cx), cx).ok()??;
                Some(format!("{}　{}", p.text(0, cx), update_label(p, &q, cx)?))
            })
            .collect()
    }

    fn product(
        &self,
        n: usize,
        color: u32,
        previous: Option<&Input>,
        cx: &mut Context<Self>,
    ) -> Div {
        let f = &self.form.products[n];
        let name = f.text(0, cx);
        let k = n + 1;
        let day = self.form.account.text(1, cx);
        let quote = f.quote(&day, cx);
        let price = quote.as_ref().ok().and_then(Option::as_ref);
        let update = price.and_then(|q| update_label(f, q, cx));
        let value = f.text(1, cx).parse::<u64>().ok().filter(|v| *v <= MAX);
        let saved = self.history.last().and_then(|e| {
            e.snapshot
                .input
                .data
                .positions
                .iter()
                .find(|p| p.product == name)
        });
        let old = previous.and_then(|i| i.data.positions.iter().find(|p| p.product == name));
        let mut head = stack().gap_1().flex_1().min_w(px(166.));
        if f.managing {
            head = head.child(f.render(&self.form.scroll, ["商品名", "", "", "", "", "", ""]));
        } else {
            head = head.child(
                div()
                    .id(("product-name", n))
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when(!self.state.show_names, |d| d.truncate())
                    .child(name.clone())
                    .tooltip(overview::tip(name.clone())),
            );
        }
        if old.is_none() && previous.is_some() {
            head = head.child(muted("新規"))
        }
        for (baseline, prior) in [("前回", old), ("保存済み", saved)] {
            let Some(prior) = prior else { continue };
            if value.is_some_and(|v| v != prior.value)
                && !(baseline == "前回" && saved.is_some_and(|p| p.value == prior.value))
            {
                head = head.child(muted(format!("{baseline} {}", money(prior.value))))
            }
            if quote.is_ok()
                && !(baseline == "前回" && saved.is_some_and(|p| p.quote == prior.quote))
            {
                match (price, &prior.quote) {
                    (None, Some(prev)) => {
                        head = head.child(muted(format!(
                            "{baseline}の基準価額 {} → 未登録",
                            money(prev.nav)
                        )))
                    }
                    (Some(_), None) => {
                        head = head.child(muted(format!("{baseline}は未登録・価格を追加")))
                    }
                    _ => {}
                }
            }
            if let (Some(q), Some(prev)) = (price, &prior.quote) {
                let saved_q = saved.and_then(|p| p.quote.as_ref());
                if (q.nav != prev.nav || q.date != prev.date || q.source != prev.source)
                    && !(baseline == "前回"
                        && saved_q.is_some_and(|p| {
                            p.nav == prev.nav && p.date == prev.date && p.source == prev.source
                        }))
                {
                    let mut details = vec![];
                    if q.nav != prev.nav {
                        details.push(format!("基準価額 {}", money(prev.nav)))
                    }
                    if q.date != prev.date {
                        details.push(format!("価格日 {} → {}", prev.date, q.date))
                    }
                    if q.source != prev.source {
                        details.push(format!("取得元 {} → {}", prev.source, q.source))
                    }
                    head = head.child(muted(format!("{baseline}の{}", details.join("　"))));
                }
                if q.peak != prev.peak
                    && !(baseline == "前回" && saved_q.is_some_and(|p| p.peak == prev.peak))
                {
                    let label = |p: &Option<Peak>| {
                        p.as_ref().map_or_else(
                            || "未登録".to_string(),
                            |p| format!("{} {}", money(p.nav), p.date),
                        )
                    };
                    if let (Some(a), Some(b)) = (&prev.peak, &q.peak)
                        && a.source != b.source
                    {
                        head = head.child(muted(format!(
                            "{baseline}の最高値の取得元 {} → {}",
                            a.source, b.source
                        )));
                    }
                    let prior_peak = label(&prev.peak);
                    let new_peak = label(&q.peak);
                    if prior_peak != new_peak {
                        head = head.child(muted(format!(
                            "{baseline}の最高値 {prior_peak} → {new_peak}"
                        )));
                    }
                }
            }
        }
        let amount = stack()
            .gap_1()
            .w(px(232.))
            .debug_selector(|| "現在評価額（円）".into())
            .child(line().gap_1().child(muted("評価額")).child(Hint(
                f.inputs[1].entity_id(),
                "この商品の保有総額です。変更しても価格の日付は変わりません。",
                self.form.scroll.clone(),
            )))
            .child(
                line()
                    .gap_1()
                    .flex_nowrap()
                    .child(div().flex_1().min_w_0().child(f.inputs[1].clone()))
                    .child("円"),
            );
        let mut row = stack()
            .gap_2()
            .py_3()
            .border_t_1()
            .border_color(rgb(0xdce7e7))
            .child(line().justify_between().child(head).child(amount));
        if value.is_none() && !f.text(1, cx).is_empty() {
            row = row.child(muted("評価額を整数で入力"))
        }
        if let Some(q) = price {
            row = row.child(price_line(q, color));
            if q.date.as_str() < (today() - time::Duration::days(7)).to_string().as_str() {
                row = row.child(
                    div()
                        .text_sm()
                        .text_color(rgb(0x994114))
                        .child(format!("基準価額を再確認　{}", q.date)),
                );
            }
        } else if let Err(e) = quote.as_ref() {
            row = row.child(muted(e.to_string()))
        }
        if let Some(msg) = update {
            row = row.child(
                div()
                    .bg(rgb(0xe0f3ea))
                    .p_2()
                    .text_sm()
                    .text_color(rgb(0x09675e))
                    .child(msg),
            )
        }
        let mut tools = line()
            .gap_2()
            .when(!f.creating, |d| {
                d.child(
                    div()
                        .debug_selector(|| format!("価格操作 {k}"))
                        .child(control(
                            if f.expanded {
                                "閉じる"
                            } else if price.is_none() {
                                "＋ 価格を登録"
                            } else {
                                "価格を編集"
                            },
                            cx,
                            move |s, _| {
                                let p = &mut s.form.products[n];
                                p.expanded = !p.expanded;
                                s.state.focus_product = Some((n, if p.expanded { 2 } else { 1 }));
                                Ok(())
                            },
                        )),
                )
            })
            .child(
                div()
                    .debug_selector(|| format!("設定操作 {k}"))
                    .child(control(
                        if f.creating {
                            "追加を完了"
                        } else if f.managing {
                            "編集を終了"
                        } else {
                            "商品設定"
                        },
                        cx,
                        move |s, cx| {
                            if s.form.products[n].managing
                                && let Some(msg) = s.product_error(n, cx)
                            {
                                s.state.product_validation = Some(n);
                                anyhow::bail!(msg)
                            }
                            let p = &mut s.form.products[n];
                            p.creating = false;
                            p.managing = !p.managing;
                            p.picking = false;
                            p.removing = false;
                            s.state.focus_product = Some((n, usize::from(!p.managing)));
                            Ok(())
                        },
                    )),
            );
        if f.creating {
            tools = tools.child(control("追加をやめる", cx, move |s, _| {
                s.form.products.remove(n);
                s.state.refocus = true;
                Ok(())
            }));
        } else if f.managing {
            tools = tools
                .child(control(
                    format!("商品 {k} の所属を変更"),
                    cx,
                    move |s, _| {
                        let p = &mut s.form.products[n];
                        p.picking = !p.picking;
                        p.removing = false;
                        Ok(())
                    },
                ))
                .child(control(
                    format!("商品 {k} を外す…"),
                    cx,
                    move |s, _| {
                        let p = &mut s.form.products[n];
                        p.removing = !p.removing;
                        p.picking = false;
                        Ok(())
                    },
                ));
            if f.removing {
                tools = tools.child(control(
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
                    if !name.trim().is_empty() {
                        tools = tools.child(control(
                            format!("資産 {}　{name}", j + 1),
                            cx,
                            move |s, _| {
                                let p = &mut s.form.products[n];
                                p.selected = Some(target);
                                s.state.refocus = true;
                                p.picking = false;
                                Ok(())
                            },
                        ))
                    }
                }
            }
        }
        if f.renamed_quote(cx) {
            row = row.child(
                line()
                    .child(format!("「{}」の価格を引き継ぎますか？", f.price_owner))
                    .child(control(
                        "同じ商品として引き継ぐ",
                        cx,
                        move |s, cx| {
                            let p = &mut s.form.products[n];
                            p.confirmed_name = p.text(0, cx);
                            s.state.refocus = true;
                            Ok(())
                        },
                    ))
                    .child(control("価格欄を空にする", cx, move |s, cx| {
                        s.form.products[n].clear_quote(cx);
                        s.form.products[n].expanded = true;
                        s.state.focus_product = Some((n, 2));
                        Ok(())
                    })),
            )
        }
        if f.expanded || price.is_some_and(|q| update_label(f, q, cx).is_some()) {
            tools = tools.child(control("価格を元に戻す", cx, move |s, cx| {
                s.form.products[n].reset_quote(cx);
                s.form.products[n].expanded = true;
                s.state.focus_product = Some((n, 2));
                Ok(())
            }));
        }
        row = row.child(tools);
        if f.expanded {
            let mut editor = stack()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(rgb(0xf0f6f5))
                .child(f.render(
                    &self.form.scroll,
                    [
                        "",
                        "",
                        "基準価額（円）",
                        "",
                        if price.is_some_and(|q| update_label(f, q, cx).is_some()) {
                            "更新前の最高値（円）"
                        } else {
                            "過去最高値 ATH（円）"
                        },
                        if price.is_some_and(|q| update_label(f, q, cx).is_some()) {
                            "更新前の日付"
                        } else {
                            "最高値の日付（任意）"
                        },
                        "",
                    ],
                ));
            if let Some(q) = price {
                editor = editor.child(muted(format!("基準価額　{}　{}", q.date, q.source)));
                if let Some(p) = &q.peak {
                    editor = editor.child(muted(format!("最高値　{}", p.source)))
                }
                if q.date != day {
                    let nav = q.nav;
                    editor = editor.child(line().child(control(
                        format!("{day} の同額を確認"),
                        cx,
                        move |s, _| {
                            s.form.products[n].rechecked = Some((nav, day.clone()));
                            s.state.focus_product = Some((n, 2));
                            Ok(())
                        },
                    )))
                }
            }
            row = row.child(editor)
        }
        div().child(row.id(("product", n)))
    }

    pub(super) fn holdings(&self, cx: &mut Context<Self>) -> Div {
        if !self.has_assets(cx) {
            return stack()
                .child(sprout(graphs::color(1)))
                .child(title("先に資産を設定してください"))
                .child(line().child(control(
                    "アセットアロケーション設定へ",
                    cx,
                    |s, cx| {
                        s.navigate(1, cx);
                        Ok(())
                    },
                )));
        }
        let previous = self
            .history
            .iter()
            .rev()
            .nth(1)
            .map(|e| e.snapshot.input.current());
        let mut view = stack()
            .child(line().child(graphs::swatch(0)).child(title("現金と確認日")))
            .child(self.form.account.render(
                &self.form.scroll,
                ["現金残高（円）", "確認日（YYYY-MM-DD）", "", "", "", "", ""],
            ))
            .child(
                line()
                    .child(control("今日にする", cx, |s, cx| {
                        s.form.account.inputs[1] = crate::field::field(today().to_string(), cx);
                        Ok(())
                    }))
                    .child(muted(self.form.balance_source(cx))),
            );
        if let Some(old) = &previous {
            let latest = &self.history.last().unwrap().snapshot.input.data;
            let cash = self.form.account.text(0, cx).parse::<u64>().ok();
            if cash != Some(latest.cash) || cash != Some(old.data.cash) {
                view = view.child(muted(format!(
                    "現金　前回 {}　保存済み {}",
                    money(old.data.cash),
                    money(latest.cash)
                )));
            }
            let mut changes = vec![];
            for (n, p) in self
                .form
                .products
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.creating)
            {
                let name = p.text(0, cx);
                let value = p.text(1, cx).parse::<u64>().ok();
                let quote = p.quote(&self.form.account.text(1, cx), cx);
                let q = quote.as_ref().ok().and_then(Option::as_ref);
                let before = old.data.positions.iter().find(|v| v.product == name);
                let saved = latest.positions.iter().find(|v| v.product == name);
                let mut short = name.clone();
                if name.chars().count() > 14 {
                    short = format!(
                        "{}…{}",
                        name.chars().take(7).collect::<String>(),
                        name.chars()
                            .skip(name.chars().count() - 6)
                            .collect::<String>()
                    );
                }
                let mut add = |field, kind: &str, check, edited| {
                    let status = if check {
                        "要確認"
                    } else if edited {
                        "編集中"
                    } else {
                        "変更"
                    };
                    changes.push((
                        !check,
                        n,
                        field,
                        format!("{status} {kind} {}・{short}", n + 1),
                    ));
                };
                let amount_edit = saved.is_some_and(|p| Some(p.value) != value);
                if amount_edit || before.is_none_or(|v| Some(v.value) != value) {
                    add(1, "評価額", value.is_none(), amount_edit)
                }
                let prior = before.and_then(|v| v.quote.as_ref());
                let latest_quote = saved.and_then(|v| v.quote.as_ref());
                let held = value.is_some_and(|v| v > 0);
                let stale = held
                    && q.is_none_or(|q| q.date < (today() - time::Duration::days(7)).to_string());
                let missing = held && q.is_some_and(|q| q.peak.is_none());
                let nav = |q: &Quote| (q.nav, q.date.clone(), q.source.clone());
                let price_edit = saved.is_some() && latest_quote.map(nav) != q.map(nav);
                if stale || quote.is_err() || price_edit || q.map(nav) != prior.map(nav) {
                    add(2, "基準価額", stale || quote.is_err(), price_edit)
                }
                let peak = q.and_then(|q| q.peak.as_ref());
                let latest_peak = latest_quote.and_then(|q| q.peak.as_ref());
                let peak_edit = saved.is_some() && peak != latest_peak;
                let last = if peak_edit {
                    latest_peak
                } else {
                    prior.and_then(|q| q.peak.as_ref())
                };
                if missing || peak != last {
                    let date_only = peak
                        .zip(last)
                        .is_some_and(|(a, b)| a.nav == b.nav && a.date != b.date);
                    add(
                        if date_only { 5 } else { 4 },
                        if date_only {
                            "最高値日"
                        } else {
                            "最高値"
                        },
                        missing,
                        peak_edit,
                    )
                }
            }
            changes.sort();
            if !changes.is_empty() {
                let mut summary = line().gap_1().child(muted(format!(
                    "前回からの変更・要確認　{}件",
                    changes.len()
                )));
                let last = (changes.len() - 1) / 4;
                let page = self.state.change_page.min(last);
                if page > 0 {
                    summary = summary.child(control("前の変更", cx, move |s, _| {
                        s.state.change_page = page - 1;
                        s.state.refocus = true;
                        Ok(())
                    }))
                }
                if page < last {
                    summary = summary.child(control("次の変更", cx, move |s, _| {
                        s.state.change_page = page + 1;
                        s.state.refocus = true;
                        Ok(())
                    }))
                }
                for (_, n, i, label) in changes.into_iter().skip(page * 4).take(4) {
                    summary = summary.child(control(label, cx, move |s, _| {
                        s.form.products[n].expanded = i != 1;
                        s.state.focus_product = Some((n, i));
                        Ok(())
                    }))
                }
                view = view.child(summary.id("changes"))
            }
        }
        for (idx, a) in self.form.assets.iter().enumerate() {
            let id = a.id();
            let name = a.text(0, cx);
            let items: Vec<_> = self
                .form
                .products
                .iter()
                .enumerate()
                .filter(|(_, p)| p.selected == Some(id))
                .collect();
            if name.trim().is_empty() && items.is_empty() {
                continue;
            }
            let color = graphs::color(idx + 1);
            let mut group = stack().gap_1().py_3().child(
                line()
                    .justify_between()
                    .child(graphs::swatch(idx + 1))
                    .child(
                        div()
                            .id(("holding-name", idx))
                            .flex_1()
                            .min_w(px(100.))
                            .when(!self.state.show_names, |d| d.truncate())
                            .text_lg()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(name.clone())
                            .tooltip(overview::tip(name)),
                    )
                    .child(title(
                        self.holding_sum(id, cx)
                            .map(money)
                            .unwrap_or_else(|| "入力中".into()),
                    )),
            );
            if items.is_empty() {
                group = group.child(
                    line()
                        .py_2()
                        .child(sprout(color))
                        .child(muted("最初の商品を登録しましょう")),
                )
            }
            let creating = items.iter().any(|(_, p)| p.creating);
            for (n, _) in items {
                group = group.child(self.product(n, color, previous.as_ref(), cx))
            }
            view = view.child(
                div()
                    .id(("asset-group", idx))
                    .child(group.when(!creating, |d| {
                        d.child(line().child(control("＋ 商品を追加", cx, move |s, cx| {
                            s.form.add_product(id, cx);
                            s.state.focus_product = Some((s.form.products.len() - 1, 0));
                            Ok(())
                        })))
                    })),
            )
        }
        view
    }
}
