use super::*;
use gpui::{Bounds, PathBuilder, canvas, fill, point, size};

pub(super) fn color(index: usize) -> u32 {
    const COLORS: [u32; 8] = [
        0x52718c, 0x098576, 0xd48a36, 0x7257a6, 0xb55365, 0x3176bb, 0x658044, 0x925f45,
    ];
    COLORS[index % COLORS.len()]
}

pub(super) fn composition(
    items: &[(String, Option<u64>)],
    total: u64,
    percent_unit: bool,
    state: &Session,
    cx: &mut Context<Dashboard>,
) -> Div {
    let mut band = div()
        .flex()
        .w_full()
        .h(px(18.))
        .flex_shrink_0()
        .rounded_md()
        .overflow_hidden()
        .bg(rgb(0xe1eaed));
    if total == 0 || items.iter().any(|(_, v)| v.is_none()) {
        return band;
    }
    for (n, (name, value)) in items.iter().enumerate() {
        let Some(v) = value.filter(|v| *v > 0) else {
            continue;
        };
        let amount = if percent_unit {
            format!("{}%", percent(v))
        } else {
            money(v)
        };
        band = band.child(
            div()
                .id(("slice", n))
                .h_full()
                .flex_shrink_0()
                .on_hover(asset_hover(n, "band", cx))
                .when(
                    state.hover_asset.is_some() && state.hover_asset != Some(n),
                    |d| d.opacity(0.55),
                )
                .bg(rgb(color(n)))
                .tooltip(overview::tip(format!("{name}　{amount}")))
                .with_spring(
                    (if percent_unit { "ratio" } else { "amount" }, n),
                    spring(v as f32 / total as f32, state.reduce_motion),
                    |d, v| d.w(relative(v.clamp(0., 1.))),
                ),
        );
    }
    band
}

// A common 0–100% axis keeps the target marker comparable across assets.
pub(super) fn bullet(n: usize, row: &Row) -> Div {
    let current = row.current_bp;
    let target = row.target_bp;
    div().px_1().child(
        canvas(
            |_, _, _| {},
            move |b, _, w, _| {
                let x = |v: u64| b.left() + b.size.width * (v as f32 / FULL as f32);
                let mid = b.center().y;
                let track = |to, c| {
                    fill(
                        Bounds::new(
                            point(b.left(), mid - px(5.)),
                            size(x(to) - b.left(), px(10.)),
                        ),
                        rgb(c),
                    )
                };
                w.paint_quad(track(FULL, 0xe5ecef));
                if current > 0 {
                    w.paint_quad(track(current, color(n)));
                }
                for (width, c) in [(6., 0xffffff), (3., 0x142e40)] {
                    w.paint_quad(fill(
                        Bounds::new(
                            point(x(target) - px(width / 2.), b.top()),
                            size(px(width), b.size.height),
                        ),
                        rgb(c),
                    ));
                }
            },
        )
        .w_full()
        .h(px(18.)),
    )
}

pub(super) fn trend(
    records: Vec<(&str, Option<u64>, String)>,
    compact: bool,
    state: &Session,
    cx: &mut Context<Dashboard>,
) -> Div {
    let mut panel = card().gap_2().when(compact, |d| d.p_2().gap_1()).child(
        line()
            .justify_between()
            .child(title("総資産の推移"))
            .child(muted(format!("評価日順・直近{}件", records.len()))),
    );
    let details = |d: Div| {
        d.children(records.iter().rev().map(|(date, value, source)| {
            line()
                .justify_between()
                .child(muted(format!("{date}　{source}")))
                .child(value.map(money).unwrap_or_else(|| "合計不明".into()))
        }))
    };
    let totals: Vec<_> = records.iter().map(|r| r.1).collect();
    let known = totals.iter().flatten().copied();
    let Some(min) = known.clone().min() else {
        return panel
            .child(muted("総資産を算出できる記録がありません"))
            .when(state.show_names, details);
    };
    let max = known.clone().max().unwrap();
    let count = known.count();
    let slots = totals.len();

    if slots == 1 {
        return panel
            .child(
                line()
                    .child(muted(records[0].0.to_owned()))
                    .child(money(min)),
            )
            .child(muted("次の記録から推移を表示します"))
            .when(state.show_names, details);
    }
    let focus = state.hover_point.filter(|&i| i < slots);
    let readout = focus
        .map(|i| {
            let (date, amount, _) = records[i];
            format!(
                "{date}　{}",
                amount.map(money).unwrap_or_else(|| "合計不明".into())
            )
        })
        .unwrap_or_else(|| {
            format!(
                "{}　{}",
                records[slots - 1].0,
                records[slots - 1]
                    .1
                    .map(money)
                    .unwrap_or_else(|| "合計不明".into())
            )
        });
    panel = panel.child(
        div()
            .debug_selector(|| format!("推移 {:?}", focus))
            .text_sm()
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(0x0c685e))
            .child(readout),
    );
    let chart = canvas(
        |_, _, _| {},
        move |b, _, w, _| {
            for f in [0., 0.5, 1.] {
                w.paint_quad(fill(
                    Bounds::new(
                        point(b.left(), b.top() + b.size.height * f),
                        size(b.size.width, px(1.)),
                    ),
                    rgb(0xdbe5e5),
                ));
            }
            let mut prev = None;
            for (n, total) in totals.iter().enumerate() {
                let x = b.left() + b.size.width * ((n as f32 + 0.5) / slots as f32);
                if focus == Some(n) {
                    w.paint_quad(fill(
                        Bounds::new(point(x - px(1.), b.top()), size(px(2.), b.size.height)),
                        rgb(0x63bcb1),
                    ));
                }
                let Some(value) = total else {
                    prev = None;
                    continue;
                };
                let fraction = if max == min {
                    0.5
                } else {
                    (value - min) as f32 / (max - min) as f32
                };
                let p = point(x, b.bottom() - b.size.height * fraction);
                if let Some(start) = prev {
                    let mut path = PathBuilder::stroke(px(3.));
                    path.move_to(start);
                    path.line_to(p);
                    if let Ok(line) = path.build() {
                        w.paint_path(line, rgb(0x127969));
                    }
                }
                if focus == Some(n) {
                    w.paint_quad(
                        fill(
                            Bounds::new(point(x - px(7.), p.y - px(7.)), size(px(14.), px(14.))),
                            rgb(0x90dac8),
                        )
                        .corner_radii(px(7.)),
                    );
                }
                w.paint_quad(
                    fill(
                        Bounds::new(point(p.x - px(4.), p.y - px(4.)), size(px(8.), px(8.))),
                        rgb(0x095b56),
                    )
                    .corner_radii(px(4.)),
                );
                prev = Some(p);
            }
        },
    )
    .w_full()
    .h(px(if compact { 52. } else { 142. }));
    let mut plot = div().relative().py_2().child(chart);
    let mut hover = div().absolute().inset_0().flex();
    for (n, (date, value, source)) in records.iter().enumerate() {
        let value = value.map(money).unwrap_or_else(|| "合計不明".into());
        hover = hover.child(
            div()
                .id(("trend", n))
                .debug_selector(move || format!("推移点 {n}"))
                .on_hover(cx.listener(move |s, over: &bool, _, cx| {
                    if *over || s.state.hover_point == Some(n) {
                        s.state.hover_point = over.then_some(n);
                        cx.notify();
                    }
                }))
                .flex_1()
                .h_full()
                .hover(|s| s.bg(gpui::rgba(0x08746717)))
                .tooltip(overview::tip(format!("{date}　{source}\n{value}"))),
        );
    }
    plot = plot.child(hover);
    panel
        .child(
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .when(min == max, |d| d.justify_center())
                        .text_xs()
                        .text_color(rgb(0x526971))
                        .child(money(max))
                        .when(min != max, |d| d.child(money(min))),
                )
                .child(plot.flex_1().min_w_0()),
        )
        .child(
            line()
                .justify_between()
                .child(muted(records[0].0.to_owned()))
                .when(slots > 1, |d| {
                    d.child(muted(records[slots - 1].0.to_owned()))
                }),
        )
        .when(state.show_names, details)
        .when(count < slots, |d| {
            d.child(muted(format!("合計不明の{}件は空白", slots - count)))
        })
        .when(count == 1, |d| d.child(muted("合計が分かる記録は1件です")))
}
pub(super) fn swatch(n: usize) -> Div {
    div()
        .size(px(10.))
        .rounded_sm()
        .flex_shrink_0()
        .bg(rgb(color(n)))
}

pub(super) fn spring(target: f32, reduce: bool) -> gpui::SpringAnimation<f32> {
    let spring = gpui::SpringAnimation::new(gpui::SpringConfig::new(1600., 80., 1.))
        .to(target)
        .with_epsilon(0.001);
    if reduce {
        spring.playback(gpui::SpringPlayback::Completed)
    } else {
        spring
    }
}

pub(super) fn asset_hover(
    n: usize,
    source: &'static str,
    cx: &mut Context<Dashboard>,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    cx.listener(move |s, over: &bool, _, cx| {
        if *over || (s.state.hover_asset == Some(n) && s.state.hover_source == source) {
            s.state.hover_source = source;
            s.state.hover_asset = over.then_some(n);
            cx.notify();
        }
    })
}

pub(super) fn distribution(r: &Report, state: &Session, cx: &mut Context<Dashboard>) -> Div {
    use std::f32::consts::TAU;
    let active = state
        .hover_asset
        .or(state.ring_asset)
        .filter(|&n| n < r.rows.len());
    let mut sum = 0u64;
    let ends: Vec<_> = r
        .rows
        .iter()
        .map(|row| {
            sum += row.value;
            sum as f32 / r.total as f32
        })
        .collect();
    let hit = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let bounds = hit.clone();
    let edges = ends.clone();
    let ring = canvas(
        |_, _, _| {},
        move |b, _, w, _| {
            bounds.set(b);
            let mut start = 0.;
            for (n, &end) in ends.iter().enumerate() {
                let width = end - start;
                if width <= 0. {
                    continue;
                }
                let gap = (width * 0.1).min(0.003);
                let mut arc = PathBuilder::stroke(px(if active == Some(n) { 24. } else { 18. }));
                let steps = (width * 160.).ceil() as usize;
                for step in 0..=steps {
                    let angle = TAU
                        * (start + gap + (width - 2. * gap) * step as f32 / steps as f32 - 0.25);
                    let p = point(
                        b.center().x + px(52. * angle.cos()),
                        b.center().y + px(52. * angle.sin()),
                    );
                    if step == 0 {
                        arc.move_to(p)
                    } else {
                        arc.line_to(p)
                    }
                }
                if let Ok(path) = arc.build() {
                    w.paint_path(path, rgb(color(n)));
                }
                start = end;
            }
        },
    )
    .size_full();
    let mut legend = stack()
        .gap_1()
        .min_w(px(134.))
        .flex_1()
        .min_h_0()
        .max_h(px(194.))
        .id("donut-legend")
        .overflow_y_scroll();
    for (n, row) in r.rows.iter().enumerate() {
        let label = asset_label(n, &row.asset);
        legend = legend.child(
            div()
                .id(("asset-key", n))
                .debug_selector(move || format!("内訳 {n}"))
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .p_1()
                .when(active == Some(n), |d| d.bg(rgb(0xe2f2ef)))
                .child(swatch(n))
                .child(div().min_w_0().flex_1().truncate().child(label.clone()))
                .child(div().flex_shrink_0().child(money(row.value)))
                .tooltip(overview::tip(format!(
                    "{label}　{}%",
                    percent(row.current_bp)
                )))
                .on_hover(asset_hover(n, "legend", cx)),
        );
    }
    let selected = active.map(|n| &r.rows[n]);
    card().gap_2().child(title("現在の内訳")).child(
        line()
            .gap_2()
            .text_sm()
            .flex_1()
            .child(
                div()
                    .id("distribution")
                    .debug_selector(|| "構成リング".into())
                    .size(px(132.))
                    .flex_shrink_0()
                    .relative()
                    .child(ring)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .child(muted(active.map_or_else(
                                || "合計".into(),
                                |n| {
                                    if n == 0 {
                                        "現金".into()
                                    } else {
                                        format!("資産 {n}")
                                    }
                                },
                            )))
                            .child(div().font_weight(gpui::FontWeight::BOLD).child(
                                selected.map_or_else(
                                    || format!("{}資産", r.rows.len()),
                                    |row| format!("{}%", percent(row.current_bp)),
                                ),
                            )),
                    )
                    .on_mouse_move(cx.listener(move |s, e: &gpui::MouseMoveEvent, _, cx| {
                        let c = hit.get().center();
                        let x = f32::from(e.position.x - c.x);
                        let y = f32::from(e.position.y - c.y);
                        let angle = (x.atan2(-y) / TAU).rem_euclid(1.);
                        let selected = (39.0..=65.0)
                            .contains(&x.hypot(y))
                            .then(|| edges.iter().position(|&end| angle < end))
                            .flatten();
                        if selected != s.state.ring_asset {
                            s.state.ring_asset = selected;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|s, over: &bool, _, cx| {
                        if !over {
                            s.state.ring_asset = None;
                            cx.notify();
                        }
                    })),
            )
            .child(legend),
    )
}
