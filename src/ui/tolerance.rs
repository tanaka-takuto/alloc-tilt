use super::*;

pub(super) fn decision(value: Rebalance) -> Div {
    let label = match value {
        Rebalance::Within => "✓ 許容範囲内　売買不要",
        Rebalance::ToTarget => "→ 動的目標まで調整",
        Rebalance::Rounded => "△ 範囲外　円単位では目標額と一致",
    };
    line()
        .child(
            div()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(if value == Rebalance::Within {
                    0x096e63
                } else {
                    0x994114
                }))
                .child(label),
        )
        .child(muted("判定には丸め前の比率を使用"))
}

pub(super) fn setting(width: u64) -> Div {
    muted(format!("許容幅 ±{}ポイント", percent(width)))
}

pub(super) fn status(t: &Tolerance) -> Div {
    let reason = match t.reason {
        Reason::Above => "↑ 許容範囲を超過",
        Reason::Below => "↓ 許容範囲を下回る",
        Reason::Minimum => "↓ 最低保有額に不足",
        Reason::Cap => "↑ 配分上限を超過",
        Reason::Unset => "許容幅なし・目標差あり",
        Reason::OnTarget => "許容幅なし・目標額と一致",
        Reason::Within => "✓ 範囲内",
        Reason::Funding => "↔ 範囲内・資金調整",
    };
    let sign = match t.gap_yen.signum() {
        1 => "+",
        -1 => "−",
        _ => "",
    };
    let regular = matches!(
        t.reason,
        Reason::Within | Reason::OnTarget | Reason::Funding
    );
    line()
        .gap_2()
        .text_sm()
        .child(
            div()
                .text_color(rgb(if regular { 0x096e63 } else { 0x994114 }))
                .child(reason),
        )
        .when_some(t.width_bp, |d, w| d.child(setting(w)))
        .child(muted(format!(
            "目標差 {sign}{}",
            money(t.gap_yen.unsigned_abs())
        )))
}
