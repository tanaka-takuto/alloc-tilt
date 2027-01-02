use crate::form::percent;
use alloc_tilt::{Curve, FULL, Input, Row};
use gpui::{Bounds, Div, PathBuilder, canvas, div, fill, point, prelude::*, px, rgb, size};

pub fn cap_text(cap: u64, row: &Row) -> String {
    if cap == FULL {
        return "上限なし".into();
    }
    if row.cap_applied.is_none() {
        return format!(
            "上限 {}%{}",
            percent(cap),
            if row
                .matched
                .as_ref()
                .is_some_and(|s| s.add_bp > cap - row.base_bp)
            {
                "・適用中"
            } else {
                ""
            }
        );
    }
    format!(
        "上限 {}%・{}",
        percent(cap),
        if row.yen_adjustment.is_some_and(|v| v < 0) && row.cap_applied == Some(false) {
            "比率は未適用・円調整あり"
        } else if row.cap_applied == Some(true) {
            "適用中"
        } else {
            "未適用"
        }
    )
}

pub fn allocation_curve(
    plan: &alloc_tilt::Plan,
    total: Option<u64>,
    max: u64,
    index: usize,
) -> Div {
    let anchors = plan.anchors();
    let mut samples = vec![(0., plan.allocation_at(0, index) as f64)];
    let x = |amount: u64| amount as f64 / max as f64;
    for (n, &end) in anchors.iter().enumerate() {
        let value = plan.allocation_at(n, index) as f64;
        if n > 0 {
            let start = anchors[n - 1];
            let before = plan.allocation_at(n - 1, index) as f64;
            for k in 1..32 {
                let t = k as f64 / 32.;
                samples.push((
                    x(start) + (x(end) - x(start)) * t,
                    before + (value - before) * t * t * (3. - 2. * t),
                ));
            }
        }
        samples.push((x(end), value));
    }
    samples.push((1., samples.last().unwrap().1));
    let marker = total.map(x);
    let ticks: Vec<_> = anchors.into_iter().map(x).collect();
    let graph = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let pos = |x: f64, y: f64| {
                point(
                    b.left() + b.size.width * x as f32,
                    b.bottom() - b.size.height * (y / FULL as f64) as f32,
                )
            };
            for y in [0., 5000., 10000.] {
                window.paint_quad(fill(
                    Bounds::new(pos(0., y), size(b.size.width, px(1.))),
                    rgb(0xdbe5e5),
                ));
            }
            for x in ticks {
                window.paint_quad(fill(
                    Bounds::new(pos(x, 10000.), size(px(1.), b.size.height)),
                    rgb(0xdbe5e5),
                ));
            }
            let mut path = PathBuilder::stroke(px(2.5));
            path.move_to(pos(samples[0].0, samples[0].1));
            for (x, y) in samples.into_iter().skip(1) {
                path.line_to(pos(x, y));
            }
            if let Ok(line) = path.build() {
                window.paint_path(line, rgb(0x087467));
            }
            if let Some(x) = marker {
                window.paint_quad(fill(
                    Bounds::new(pos(x, 10000.), size(px(2.), b.size.height)),
                    rgb(0xc24423),
                ));
            }
        },
    )
    .w_full()
    .h(px(74.));
    div().px_2().py_1().child(graph)
}

pub fn plot(input: &Input, n: usize, row: &Row) -> Div {
    let Some(curve) = Curve::new(input, n) else {
        return div();
    };
    let cap = input.plan.assets[n].cap_bp;
    let minimum = input.plan.assets[n].minimum_yen;
    let total = input.total().unwrap_or_default().max(1);
    let floor = minimum as f64 / total as f64;
    let fixed = minimum > 0 && minimum as u128 * FULL as u128 == total as u128 * cap as u128;
    let pct = row.target_pct_1e5.unwrap_or_default();
    let current = pct as f64 / 10_000_000.;
    let plot = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let pos = |x: f64, y: f64| {
                point(
                    b.left() + b.size.width * x as f32,
                    b.bottom() - b.size.height * y as f32,
                )
            };
            for k in 0..=4 {
                let t = k as f64 / 4.;
                window.paint_quad(fill(
                    Bounds::new(pos(0., t), size(b.size.width, px(1.))),
                    rgb(0xcddfdf),
                ));
                window.paint_quad(fill(
                    Bounds::new(pos(t, 1.), size(px(1.), b.size.height)),
                    rgb(0xcddfdf),
                ));
            }
            if cap < FULL {
                window.paint_quad(fill(
                    Bounds::new(
                        pos(0., cap as f64 / FULL as f64),
                        size(b.size.width, px(2.)),
                    ),
                    rgb(0xd49a40),
                ));
            }
            if minimum > 0 {
                window.paint_quad(fill(
                    Bounds::new(pos(0., floor), size(b.size.width, px(2.))),
                    rgb(0x526ec1),
                ));
            }
            let mut path = PathBuilder::stroke(px(2.5));
            // The right edge is an open limit. Never evaluate at 100% drawdown.
            for (j, (x, y)) in curve.points().into_iter().enumerate() {
                if j == 0 {
                    path.move_to(pos(x, y))
                } else {
                    path.line_to(pos(x, y))
                }
            }
            if let Ok(line) = path.build() {
                window.paint_path(line, rgb(0x087467))
            }
            let p = pos(curve.drop, current);
            window.paint_quad(gpui::quad(
                Bounds::new(p - point(px(6.), px(6.)), size(px(12.), px(12.))),
                px(6.),
                rgb(0xc24423),
                px(2.),
                rgb(0xffffff),
                Default::default(),
            ));
        },
    )
    .w_full()
    .h(px(132.));
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_sm()
        .child(format!(
            "● 現在　下落 {}% → 動的 {}.{:05}%　　{}",
            percent(row.drop_bp),
            pct / 100000,
            pct % 100000,
            cap_text(cap, row)
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .h(px(148.))
                        .child("100%")
                        .child("50%")
                        .child("0%"),
                )
                .child(div().flex_1().mx_2().child(plot)),
        )
        .child(
            div()
                .ml_10()
                .flex()
                .justify_between()
                .child("0%")
                .child("下落率 50%")
                .child("100%未満"),
        )
        .child(if fixed {
            format!("上下限が同じため {}%（{minimum} 円）に固定", percent(cap))
        } else if minimum > 0 {
            format!("赤は現在、金は上限、青は最低保有額 {minimum} 円。ほかの価格は固定。")
        } else {
            "縦軸は動的目標。ほかの価格は固定。赤い点は現在、金色の線は上限。".into()
        })
}
