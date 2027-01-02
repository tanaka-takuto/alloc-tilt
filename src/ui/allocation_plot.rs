use super::*;
use gpui::{Bounds, PathBuilder, canvas, fill, point, size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Plot {
    pub focus: Option<gpui::FocusHandle>,
    top: Rc<Cell<gpui::Pixels>>,
    selected: Option<String>,
    hover: Option<u64>,
    cursor: Option<u64>,
    cache: RefCell<Option<Series>>,
}

struct Series {
    plan: Plan,
    max: u64,
    values: Rc<Vec<(u64, Vec<u64>)>>,
}

fn domain(plan: &Plan, total: Option<u64>) -> u64 {
    let end = plan
        .anchors()
        .last()
        .copied()
        .unwrap_or_default()
        .max(total.unwrap_or_default());
    if end == 0 {
        1_000_000
    } else {
        (end + end.div_ceil(5)).min(MAX)
    }
}

fn samples(plan: &Plan, max: u64) -> Vec<(u64, Vec<u64>)> {
    // Include every knot even when several fall within one pixel.
    let mut yen = plan.anchors();
    for pair in plan.anchors().windows(2) {
        yen.push(pair[0] + (pair[1] - pair[0]) / 2);
    }
    yen.extend((0..=256).map(|k| max * k / 256));
    yen.sort_unstable();
    yen.dedup();
    yen.into_iter().map(|v| (v, plan.base_bps(v))).collect()
}

// Arrow keys advance one percent of the domain, stopping at each setting.
fn advance(at: u64, max: u64, anchors: &[u64], right: bool) -> u64 {
    let step = max.div_ceil(100);
    if right {
        let next = anchors.partition_point(|&v| v <= at);
        (at + step).min(anchors.get(next).copied().unwrap_or(max))
    } else {
        let before = anchors.partition_point(|&v| v < at);
        at.saturating_sub(step)
            .max(anchors[..before].last().copied().unwrap_or(0))
    }
}

fn axis(v: u64) -> String {
    for (unit, label) in [(100_000_000, "億円"), (10_000, "万円")] {
        if v >= unit {
            let s = format!("{:.2}", v as f64 / unit as f64);
            let approx = if v.is_multiple_of(unit / 100) {
                ""
            } else {
                "約"
            };
            return format!(
                "{approx}{}{label}",
                s.trim_end_matches('0').trim_end_matches('.')
            );
        }
    }
    money(v)
}

impl Plot {
    pub fn reset(&mut self) {
        self.hover = None;
        self.cursor = None;
        self.selected = None;
    }
    pub fn reveal(&self, scroll: &gpui::ScrollHandle, w: &Window) -> bool {
        if self.focus.as_ref().is_none_or(|f| !f.is_focused(w)) {
            return false;
        }
        let mut offset = scroll.offset();
        offset.y = scroll.bounds().top() - self.top.get();
        scroll.set_offset(offset);
        true
    }
    fn series(&self, plan: &Plan, max: u64) -> Rc<Vec<(u64, Vec<u64>)>> {
        let mut cache = self.cache.borrow_mut();
        if let Some(s) = cache.as_ref()
            && s.plan == *plan
            && s.max == max
        {
            return s.values.clone();
        }
        let values = Rc::new(samples(plan, max));
        *cache = Some(Series {
            plan: plan.clone(),
            max,
            values: values.clone(),
        });
        values
    }
}

impl Dashboard {
    pub(super) fn allocation_plot(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.state.plot;
        let compact = self.state.viewport.is_some_and(|s| s.width < px(900.));
        let top = state.top.clone();
        let scroll = self.form.scroll.clone();
        let mut panel = card()
            .gap_2()
            .when(compact, |d| d.gap_1().p_2())
            .relative()
            .id("base-chart")
            .track_focus(state.focus.as_ref().unwrap())
            .focus(|d| d.border_color(rgb(0x087467)))
            .child(
                canvas(
                    move |b, _, _| top.set(b.top() - scroll.offset().y),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                line()
                    .justify_between()
                    .child(title("総資産と基本配分"))
                    .child(muted("逆張り・最低額などの調整前")),
            );
        let data = self.form.allocation(cx).and_then(|i| {
            i.evaluate(today())?;
            Ok(i.plan)
        });
        let plan = match data {
            Ok(p) => p,
            Err(e) => {
                return div()
                    .child(panel.child(div().text_color(rgb(0xa23d24)).child(format!("{e:#}"))));
            }
        };
        let total = self.form.draft_total(cx);
        let anchors = plan.anchors();
        let marks = anchors.clone();
        let stops = anchors.clone();
        let max = domain(&plan, total);
        let selected = plan
            .assets
            .iter()
            .position(|a| Some(&a.name) == state.selected.as_ref());
        let at = state
            .hover
            .or(state.cursor)
            .filter(|v| *v <= max)
            .or(total)
            .unwrap_or_else(|| anchors.first().copied().unwrap_or_default());
        let values = plan.base_bps(at);
        let positive = plan.positive_bases(at);
        let names: Vec<_> = plan.assets.iter().map(|a| a.name.clone()).collect();
        let mut legend = line().gap_1().text_sm();
        for (n, a) in plan.assets.iter().enumerate() {
            let name = a.name.clone();
            let label = asset_label(n, &a.name);
            let value = base_label(values[n], positive[n]);
            legend = legend.child(
                div()
                    .id(("base-legend", n))
                    .debug_selector(move || format!("基本配分凡例 {n}"))
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .max_w_full()
                    .rounded_md()
                    .p_1()
                    .hover(|d| d.bg(rgb(0xe1f0ee)))
                    .when(selected == Some(n), |d| {
                        d.bg(rgb(0xc5e4de)).font_weight(gpui::FontWeight::BOLD)
                    })
                    .child(graphs::swatch(n))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(112.))
                            .truncate()
                            .child(label.clone()),
                    )
                    .child(div().flex_shrink_0().child(value.clone()))
                    .tooltip(overview::tip(format!("{label}　{value}")))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.state.plot.selected = (selected != Some(n)).then(|| name.clone());
                        cx.notify();
                    })),
            );
        }
        let series = state.series(&plan, max);
        let hit = Rc::new(Cell::new(Bounds::default()));
        let bounds = hit.clone();
        let cursor = state.hover.or(state.cursor).filter(|v| *v <= max);
        let plot = canvas(
            |_, _, _| {},
            move |b, _, w, _| {
                bounds.set(b);
                let pos = |v: u64, bp: u64| {
                    point(
                        b.left() + b.size.width * (v as f64 / max as f64) as f32,
                        b.bottom() - b.size.height * (bp as f32 / FULL as f32),
                    )
                };
                for y in [0, FULL / 2, FULL] {
                    w.paint_quad(fill(
                        Bounds::new(pos(0, y), size(b.size.width, px(1.))),
                        rgb(0xc5d6db),
                    ));
                }
                let mut floor = vec![0; series.len()];
                for n in 0..series[0].1.len() {
                    if selected.is_some_and(|i| i != n) {
                        continue;
                    }
                    let mut path = if selected.is_some() {
                        PathBuilder::stroke(px(3.))
                    } else {
                        PathBuilder::fill()
                    };
                    for (i, (v, ratios)) in series.iter().enumerate() {
                        let p = pos(*v, floor[i] + ratios[n]);
                        if i == 0 {
                            path.move_to(p)
                        } else {
                            path.line_to(p)
                        }
                    }
                    if selected.is_none() {
                        for (i, (v, ratios)) in series.iter().enumerate().rev() {
                            path.line_to(pos(*v, floor[i]));
                            floor[i] += ratios[n];
                        }
                        path.close();
                    }
                    if let Ok(p) = path.build() {
                        w.paint_path(p, rgb(graphs::color(n)))
                    }
                }
                let vertical = |v: u64, width: f32| {
                    Bounds::new(
                        pos(v, FULL) - point(px(width / 2.), px(0.)),
                        size(px(width), b.size.height),
                    )
                };
                for v in anchors {
                    w.paint_quad(fill(vertical(v, 1.), gpui::rgba(0x152f3988)));
                    w.paint_quad(fill(
                        Bounds::new(pos(v, FULL) - point(px(3.), px(3.)), size(px(6.), px(6.))),
                        rgb(0x17323a),
                    ));
                }
                if let Some(v) = total {
                    w.paint_quad(fill(vertical(v, 4.), rgb(0xffffff)));
                    w.paint_quad(fill(vertical(v, 2.), rgb(0xb33145)));
                }
                if let Some(v) = cursor
                    && Some(v) != total
                {
                    w.paint_quad(fill(vertical(v, 3.), rgb(0xffffff)));
                    w.paint_quad(fill(vertical(v, 1.), rgb(0x132c38)));
                }
            },
        )
        .size_full();
        let area = div()
            .id("allocation-area")
            .debug_selector(|| "基本配分グラフ".into())
            .flex_1()
            .min_w_0()
            .h(px(if compact { 106. } else { 142. }))
            .child(plot)
            .on_mouse_move(cx.listener(move |s, e: &gpui::MouseMoveEvent, _, cx| {
                let b = hit.get();
                let x =
                    (f32::from(e.position.x - b.left()) / f32::from(b.size.width)).clamp(0., 1.);
                let amount = (max as f64 * x as f64).round() as u64;
                let v = marks
                    .iter()
                    .copied()
                    .min_by_key(|a| a.abs_diff(amount))
                    .filter(|v| {
                        v.abs_diff(amount) as f64 * f32::from(b.size.width) as f64
                            <= 3. * max as f64
                    })
                    .unwrap_or(amount);
                if s.state.plot.hover != Some(v) {
                    s.state.plot.hover = Some(v);
                    cx.notify()
                }
            }))
            .on_hover(cx.listener(|s, over: &bool, _, cx| {
                if !over {
                    s.state.plot.hover = None;
                    cx.notify()
                }
            }));
        let status = if plan.schedule.as_ref().is_none_or(|s| s.points.is_empty()) {
            "固定配分"
        } else {
            "■ 設定額"
        };
        panel = panel
            .child(
                line().gap_2().child(muted(status)).child(
                    div()
                        .debug_selector(|| "現在の総資産".into())
                        .text_sm()
                        .text_color(rgb(0xa0283c))
                        .child(
                            total
                                .map(|t| format!("┃ 現在 {}", money(t)))
                                .unwrap_or_else(|| "現在額なし".into()),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        stack()
                            .w(px(40.))
                            .flex_shrink_0()
                            .justify_between()
                            .h(px(if compact { 120. } else { 156. }))
                            .text_xs()
                            .text_color(rgb(0x526971))
                            .child("100%")
                            .child("50%")
                            .child("0%"),
                    )
                    .child(area),
            )
            .child(
                div()
                    .flex()
                    .ml(px(40.))
                    .child(div().flex_1().min_w_0().child(muted("0 円")))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .child(muted(axis(max / 2)).debug_selector(|| "中央目盛り".into())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .justify_end()
                            .child(muted(axis(max))),
                    ),
            )
            .child(
                line()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(format!("試算額 {}", money(at))),
                    )
                    .child(muted(match selected {
                        Some(0) => format!("現金　{}", base_label(values[0], positive[0])),
                        Some(n) => format!("資産 {n}　{}", base_label(values[n], positive[n])),
                        None => "資産を選んで折れ線表示".into(),
                    })),
            )
            .child(legend)
            .child(muted("← → 金額　Enter 資産を切替　Esc 全体に戻る"))
            .when(self.state.show_names, |d| {
                d.children(plan.assets.iter().enumerate().map(|(n, a)| {
                    muted(format!(
                        "{}　{}",
                        asset_label(n, &a.name),
                        base_label(values[n], positive[n])
                    ))
                }))
            })
            .on_key_down(cx.listener(move |s, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.modifiers != Default::default() || e.prefer_character_input {
                    return;
                }
                let p = &mut s.state.plot;

                match e.keystroke.key.as_str() {
                    "left" => p.cursor = Some(advance(at, max, &stops, false)),
                    "right" => p.cursor = Some(advance(at, max, &stops, true)),
                    "enter" if !e.is_held => {
                        p.selected = names.get(selected.map_or(0, |n| n + 1)).cloned()
                    }
                    "escape" => p.reset(),
                    _ => return,
                }
                p.hover = None;
                cx.stop_propagation();
                cx.notify();
            }));
        div().child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scheduled() -> Input {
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
        i
    }
    #[test]
    fn samples_match_report_inside_and_outside_schedule() {
        let i = scheduled();
        let max = domain(&i.plan, None);
        let data = samples(&i.plan, max);
        for (yen, expected) in [
            (0, [2000, 5000, 3000]),
            (500000, [2000, 5000, 3000]),
            (1000000, [3000, 5500, 1500]),
            (1500000, [4000, 6000, 0]),
            (max, [4000, 6000, 0]),
        ] {
            let point = data.iter().find(|p| p.0 == yen).unwrap();
            assert_eq!(point.1, expected);
            assert_eq!(point.1, i.plan.base_bps(yen));
        }
        let actual = i
            .calculate(today())
            .unwrap()
            .rows
            .into_iter()
            .map(|r| r.base_bp)
            .collect::<Vec<_>>();
        assert_eq!(actual, [3000, 5500, 1500]);
        assert_eq!(axis(1500000), "150万円");
        assert_eq!(axis(150000000), "1.5億円");
        assert_eq!(domain(&i.plan, Some(MAX)), MAX);
        assert_eq!(
            samples(&sample().plan, MAX).last().unwrap().1,
            [2000, 5000, 3000]
        );
    }
    #[test]
    fn arrows_visit_settings_between_steps() {
        let knots = [300000, 900000, 1800000, 3000000];
        assert_eq!(advance(299999, 3600000, &knots, true), 300000);
        assert_eq!(advance(3020000, 3600000, &knots, false), 3000000);
        assert_eq!(advance(300000, 3600000, &knots, false), 264000);
        assert_eq!(advance(3000000, 3600000, &knots, true), 3036000);
    }
    #[gpui::test]
    fn graph_focus_hover_and_selection(cx: &mut gpui::TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            crate::field::bind(cx);
            let form = Form::new(Some(&scheduled()), cx);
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
        for width in [1100., 640.] {
            cx.simulate_resize(gpui::size(px(width), px(600.)));
            cx.run_until_parked();
            for key in ["cmd-2", "cmd-g", "enter", "right"] {
                cx.simulate_keystrokes(key);
                cx.run_until_parked();
            }
            let b = cx.debug_bounds("基本配分グラフ").unwrap();
            let tick = cx.debug_bounds("中央目盛り").unwrap();
            assert!(
                f32::from(tick.center().x - b.center().x).abs() <= 1.,
                "{tick:?} {b:?}"
            );
            view.read_with(cx, |s, _| {
                assert!(s.form.scroll.bounds().contains(&b.center()));
                assert_eq!(s.state.plot.selected.as_deref(), Some(CASH));
                assert_eq!(s.state.plot.cursor, Some(1018000));
            });
            cx.simulate_mouse_move(b.center(), None, Default::default());
            cx.run_until_parked();
            view.read_with(cx, |s, _| assert_eq!(s.state.plot.hover, Some(900000)));
            let legend = cx.debug_bounds("基本配分凡例 1").unwrap();
            cx.simulate_click(legend.center(), Default::default());
            cx.run_until_parked();
            view.read_with(cx, |s, cx| {
                assert_eq!(s.state.plot.selected.as_deref(), Some("海の株式"));
                assert_eq!(s.form.values(cx), s.state.original)
            });
            cx.simulate_keystrokes("cmd-1");
            cx.run_until_parked();
        }
    }
}
