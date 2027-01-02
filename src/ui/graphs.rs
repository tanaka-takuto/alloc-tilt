use super::*;
use gpui::{Bounds, PathBuilder, canvas, fill, point, size};

pub(super) fn color(index: usize) -> u32 {
    const COLORS: [u32; 8] = [
        0x52718c, 0x098576, 0xd48a36, 0x7257a6, 0xb55365, 0x3176bb, 0x658044, 0x925f45,
    ];
    COLORS[index % COLORS.len()]
}

pub(super) fn composition(items: &[(String, Option<u64>)], total: u64, percent_unit: bool) -> Div {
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
                .w(relative(v as f32 / total as f32))
                .bg(rgb(color(n)))
                .tooltip(overview::tip(format!("{name}　{amount}"))),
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

pub(super) fn trend(records: Vec<(&str, Option<u64>, String)>, compact: bool) -> Div {
    let mut panel = card().gap_2().when(compact, |d| d.p_2().gap_1()).child(
        line()
            .justify_between()
            .child(title("総資産の推移"))
            .child(muted(format!("評価日順・直近{}件", records.len()))),
    );
    let totals: Vec<_> = records.iter().map(|r| r.1).collect();
    let mut known = totals.iter().flatten().copied();
    let Some(min) = known.clone().min() else {
        return panel.child(muted("総資産を算出できる記録がありません"));
    };
    let max = known.clone().max().unwrap();
    let count = known.by_ref().count();
    let slots = totals.len();
    let range = if min == max {
        money(min)
    } else {
        format!("{} 〜 {}", money(min), money(max))
    };
    if slots == 1 {
        return panel
            .child(line().child(muted(records[0].0.to_owned())).child(range))
            .child(muted("次の記録から推移を表示します"));
    }
    panel = panel.child(muted(range));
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
                let Some(value) = total else {
                    prev = None;
                    continue;
                };
                let fraction = if max == min {
                    0.5
                } else {
                    (value - min) as f32 / (max - min) as f32
                };
                let p = point(
                    b.left() + b.size.width * ((n as f32 + 0.5) / slots as f32),
                    b.bottom() - b.size.height * fraction,
                );
                if let Some(start) = prev {
                    let mut path = PathBuilder::stroke(px(3.));
                    path.move_to(start);
                    path.line_to(p);
                    if let Ok(line) = path.build() {
                        w.paint_path(line, rgb(0x127969));
                    }
                }
                w.paint_quad(fill(
                    Bounds::new(point(p.x - px(4.), p.y - px(4.)), size(px(8.), px(8.))),
                    rgb(0x095b56),
                ));
                prev = Some(p);
            }
        },
    )
    .w_full()
    .h(px(if compact { 52. } else { 112. }));
    let mut plot = div().relative().py_2().child(chart);
    let mut hover = div().absolute().inset_0().flex();
    for (n, (date, value, source)) in records.iter().enumerate() {
        let value = value.map(money).unwrap_or_else(|| "合計不明".into());
        hover = hover.child(
            div()
                .id(("trend", n))
                .flex_1()
                .h_full()
                .hover(|s| s.bg(gpui::rgba(0x08746717)))
                .tooltip(overview::tip(format!("{date}　{source}\n{value}"))),
        );
    }
    plot = plot.child(hover);
    panel
        .child(plot)
        .child(
            line()
                .justify_between()
                .child(muted(records[0].0.to_owned()))
                .when(slots > 1, |d| {
                    d.child(muted(records[slots - 1].0.to_owned()))
                }),
        )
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
