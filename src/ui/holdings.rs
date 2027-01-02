use super::*;
use crate::form::{Fields, Hint};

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
    cx.simulate_keystrokes("cmd-3");
    cx.run_until_parked();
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
    for _ in 0..17 {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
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
                d.child(div().text_xs().child(p.date.clone()))
            });
    } else {
        row = row.child("最高値は未登録")
    }
    row
}

impl Dashboard {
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
        let edited =
            saved.is_some_and(|p| Some(p.value) != value || quote.as_ref().ok() != Some(&p.quote));
        let old = if edited {
            saved
        } else {
            previous.and_then(|i| i.data.positions.iter().find(|p| p.product == name))
        };
        let baseline = if edited { "保存済み" } else { "前回" };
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
        if let Some(old) = old {
            if value.is_some_and(|v| v != old.value) {
                head = head.child(muted(format!("{baseline} {}", money(old.value))))
            }
            if quote.as_ref().is_ok_and(|q| q != &old.quote) {
                head = head.child(muted(
                    old.quote.as_ref().map_or("価格を追加".into(), |q| {
                        format!("{baseline}の基準価額 {}", money(q.nav))
                    }),
                ));
            }
        } else if previous.is_some() {
            head = head.child(muted("新規"))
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
                        .child(button(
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
                                s.state.refocus = !p.expanded;
                                Ok(())
                            },
                        )),
                )
            })
            .child(
                div()
                    .debug_selector(|| format!("設定操作 {k}"))
                    .child(button(
                        if f.creating {
                            "追加を完了"
                        } else if f.managing {
                            "編集を終了"
                        } else {
                            "商品設定"
                        },
                        cx,
                        move |s, cx| {
                            let p = &mut s.form.products[n];
                            anyhow::ensure!(
                                !p.managing || !p.text(0, cx).trim().is_empty(),
                                "商品名を入力してください"
                            );
                            anyhow::ensure!(
                                !p.creating || p.text(1, cx).parse::<u64>().is_ok_and(|v| v <= MAX),
                                "評価額を入力してください"
                            );
                            p.creating = false;
                            p.managing = !p.managing;
                            p.picking = false;
                            p.removing = false;
                            s.state.refocus = true;
                            Ok(())
                        },
                    )),
            );
        if f.creating {
            tools = tools.child(button("追加をやめる", cx, move |s, _| {
                s.form.products.remove(n);
                s.state.refocus = true;
                Ok(())
            }));
        } else if f.managing {
            tools = tools
                .child(button(
                    format!("商品 {k} の所属を変更"),
                    cx,
                    move |s, _| {
                        let p = &mut s.form.products[n];
                        p.picking = !p.picking;
                        p.removing = false;
                        Ok(())
                    },
                ))
                .child(button(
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
                    if !name.trim().is_empty() {
                        tools = tools.child(button(
                            format!("資産 {}　{name}", j + 1),
                            cx,
                            move |s, _| {
                                let p = &mut s.form.products[n];
                                p.selected = Some(target);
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
        }
        if f.expanded || price.is_some_and(|q| update_label(f, q, cx).is_some()) {
            tools = tools.child(button("価格を元に戻す", cx, move |s, cx| {
                s.form.products[n].reset_quote(cx);
                s.state.refocus = true;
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
                    editor = editor.child(line().child(button(
                        format!("{day} の同額を確認"),
                        cx,
                        move |s, _| {
                            s.form.products[n].rechecked = Some((nav, day.clone()));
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
                .child(line().child(button(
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
                    .child(button("今日にする", cx, |s, cx| {
                        s.form.account.inputs[1] = crate::field::field(today().to_string(), cx);
                        Ok(())
                    }))
                    .child(muted(self.form.balance_source(cx))),
            );
        if let Some(old) = &previous {
            let mut changes = vec![];
            for (n, p) in self.form.products.iter().enumerate() {
                let name = p.text(0, cx);
                let q = p.quote(&self.form.account.text(1, cx), cx);
                let before = old.data.positions.iter().find(|v| v.product == name);
                let check = q.as_ref().map_or(true, |q| {
                    q.as_ref().is_none_or(|q| {
                        q.peak.is_none() || q.date < (today() - time::Duration::days(7)).to_string()
                    })
                });
                let edited = self.history.last().is_some_and(|e| {
                    e.snapshot
                        .input
                        .data
                        .positions
                        .iter()
                        .find(|p| p.product == name)
                        .is_some_and(|v| {
                            Some(v.value) != p.text(1, cx).parse().ok()
                                || q.as_ref().ok() != Some(&v.quote)
                        })
                });
                if check
                    || edited
                    || before.is_none_or(|v| {
                        Some(v.value) != p.text(1, cx).parse().ok()
                            || q.as_ref().ok() != Some(&v.quote)
                    })
                {
                    changes.push((!check, n, name, edited))
                }
            }
            changes.sort();
            if !changes.is_empty() {
                let mut summary = line().gap_1().child(muted(format!(
                    "前回からの変更・要確認　{}件",
                    changes.len()
                )));
                for (ok, n, name, edited) in changes {
                    summary = summary.child(button(
                        format!(
                            "{} {}",
                            if !ok {
                                "要確認"
                            } else if edited {
                                "編集中"
                            } else {
                                "変更"
                            },
                            name
                        ),
                        cx,
                        move |s, _| {
                            s.form.products[n].expanded = !ok;
                            s.state.focus_product = Some((n, 1));
                            Ok(())
                        },
                    ))
                }
                view = view.child(summary.max_h(px(94.)).id("changes").overflow_y_scroll())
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
            for (n, _) in items {
                group = group.child(self.product(n, color, previous.as_ref(), cx))
            }
            view = view.child(
                div()
                    .id(("asset-group", idx))
                    .child(group.child(line().child(button(
                        "＋ 商品を追加",
                        cx,
                        move |s, cx| {
                            s.form.add_product(id, cx);
                            s.state.focus_product = Some((s.form.products.len() - 1, 0));
                            Ok(())
                        },
                    )))),
            )
        }
        view
    }
}
