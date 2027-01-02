use super::*;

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

fn difference(current: u64, target: u64) -> String {
    let sign = match target.cmp(&current) {
        std::cmp::Ordering::Greater => "+",
        std::cmp::Ordering::Less => "−",
        std::cmp::Ordering::Equal => "",
    };
    format!("{sign}{} pt", percent(target.abs_diff(current)))
}

pub(super) fn comparison(n: usize, row: &Row, asset: &Asset) -> Div {
    let label = asset_label(n, &row.asset);
    let gap = difference(row.current_bp, row.target_bp);
    stack()
        .debug_selector(move || format!("比較 {n}"))
        .gap_1()
        .child(
            div()
                .id(("comparison-name", n))
                .font_weight(gpui::FontWeight::BOLD)
                .truncate()
                .child(label.clone())
                .tooltip(tip(label)),
        )
        .child(
            line()
                .gap_1()
                .justify_between()
                .text_sm()
                .child(format!("{}% → {}%", percent(row.current_bp), percent(row.target_bp)))
                .child(
                    div()
                        .id(("comparison-gap", n))
                        .rounded_md()
                        .px_2()
                        .bg(rgb(0xe3f2ef))
                        .text_color(rgb(0x095a51))
                        .child(gap)
                        .tooltip(tip("動的目標から現在の配分を引いた差です。表示上の丸めにより、許容幅の判定と異なる場合があります。".into())),
                ),
        )
        .child(bar(row.current_bp, 0x527cc1))
        .child(bar(row.target_bp, 0x118377))
        .when(asset.minimum_yen > 0, |d| d.child(minimum_label(asset, Some(row.value))))
        .when_some(row.tolerance.as_ref(), |d, t| d.child(tolerance::status(t)))
}

#[test]
fn gap_uses_displayed_percentages_in_percentage_points() {
    assert_eq!(difference(5500, 5200), "−3.00 pt");
    assert_eq!(difference(0, 1), "+0.01 pt");
    assert_eq!(difference(FULL, FULL), "0.00 pt");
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
        visible(cx, "比較 2");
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
