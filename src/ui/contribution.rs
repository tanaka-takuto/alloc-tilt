use super::*;
use crate::field::{TextInput, field};
use gpui::Entity;

fn deposit_reason(reason: Reason) -> &'static str {
    match reason {
        Reason::Minimum => "最低保有額に不足",
        Reason::Cap => "配分上限を超過",
        Reason::Above => "許容範囲の上端を超過",
        Reason::Below => "許容範囲の下端を下回る",
        Reason::Unset => "許容幅なし・目標額との差あり",
        Reason::OnTarget => "許容幅なし・目標額と一致",
        Reason::Within | Reason::Funding => "許容範囲内",
    }
}

pub(super) fn open(cx: &mut Context<Dashboard>) -> Div {
    line().child(button("追加資金だけで試算", cx, |s, cx| {
        s.navigate(3, cx);
        if !s.state.read_failed && !s.history.is_empty() {
            s.state.deposit = Some(field(String::new(), cx));
        }
        Ok(())
    }))
}

pub(super) fn view(input: &Input, amount: &Entity<TextInput>, cx: &mut Context<Dashboard>) -> Div {
    let close = button("通常の表示に戻る", cx, |s, cx| {
        s.navigate(3, cx);
        Ok(())
    });
    let field = div()
        .w(px(210.))
        .debug_selector(|| "追加投資額".into())
        .child(amount.clone());
    let description = "保存済みの残高を使います。下書きは含みません。売却・既存現金の取り崩し・保存・発注は行いません。";
    let mut panel = card()
        .child(line().child(title("追加資金だけで試算")).child(close))
        .child(muted(description))
        .child(line().child("追加投資額（円）").child(field));
    let raw = amount.read(cx).content.trim();
    if raw.is_empty() {
        return panel.child(muted(
            "1円以上の整数を入力すると、買付額と現金に残す額を表示します。",
        ));
    }
    let result = raw
        .parse::<u64>()
        .map_err(|e| match e.kind() {
            std::num::IntErrorKind::PosOverflow => {
                anyhow::anyhow!("追加投資額は{}以下にしてください", money(MAX))
            }
            _ => anyhow::anyhow!("追加投資額は半角数字で入力してください（例 50000）"),
        })
        .and_then(|v| input.contribution(today(), v));
    let c = match result {
        Ok(c) => c,
        Err(e) => {
            return panel.child(
                div()
                    .text_color(rgb(0x943d16))
                    .child(format!("試算できません。{e:#}")),
            );
        }
    };
    let summary = line()
        .debug_selector(|| "追加資金の内訳".into())
        .child(title(format!("買付合計 {}", money(c.purchases_yen))))
        .child(format!("現金に残す額 {}", money(c.retained_yen)))
        .child(format!("入金後の総資産 {}", money(c.total_yen)));
    let reason = match c.rebalance_at_deposit {
        Some(Rebalance::Within) => "入金後は全資産が許容範囲内です。追加資金は現金に残します。",
        Some(Rebalance::Rounded) => {
            "入金後は許容範囲外ですが、円単位では目標額と一致します。追加資金は現金に残します。"
        }
        Some(Rebalance::ToTarget) => {
            "入金後は調整が必要です。各資産の入金直後の判定をご確認ください。"
        }
        None => "許容幅は未設定です。最低保有額・配分上限と目標額との差を確認します。",
    };
    panel = panel.child(summary).child(muted(reason));
    if c.purchases_yen > 0 {
        panel = panel.child(muted(
            "最低保有額を優先し、残りは目標までの不足額に比例して配分します。",
        ));
    }
    for r in c.rows {
        let verdict = format!("入金直後　{}", deposit_reason(r.reason_at_deposit));
        let action = if r.asset == CASH {
            "現金に残す"
        } else {
            "買付"
        };
        let difference = match r.gap_yen.cmp(&0) {
            std::cmp::Ordering::Greater => {
                format!("目標まであと{}", money(r.gap_yen.unsigned_abs()))
            }
            std::cmp::Ordering::Less => format!("目標を{}超過", money(r.gap_yen.unsigned_abs())),
            _ => "目標額と一致".to_owned(),
        };
        panel = panel.child(
            stack()
                .border_t_1()
                .border_color(rgb(0xdbe5e5))
                .pt_2()
                .child(
                    line().child(div().max_w_full().child(r.asset)).child(
                        div()
                            .text_color(rgb(0x116c63))
                            .child(format!("{action} {}", money(r.added_yen))),
                    ),
                )
                .child(muted(verdict.clone()).debug_selector(move || verdict.clone()))
                .child(muted(format!(
                    "現在 {} → 試算後 {}　目標 {}　{difference}",
                    money(r.current_yen),
                    money(r.projected_yen),
                    money(r.target_yen)
                ))),
        );
    }
    panel
}

#[gpui::test]
fn contribution_renders_simultaneous_reasons(cx: &mut gpui::TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| simultaneous_reasons(cx));
    for (width, height) in [(640., 600.), (1100., 780.)] {
        cx.simulate_resize(gpui::size(px(width), px(height)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("追加資金の内訳").is_some());
        let cap = cx.debug_bounds("入金直後　配分上限を超過").unwrap();
        let minimum = cx.debug_bounds("入金直後　最低保有額に不足").unwrap();
        assert!(cap.bottom() < minimum.top());
        assert!(cap.right() <= px(width) && minimum.right() <= px(width));
        assert!(cx.update(|window, _| !window.painted_quads().is_empty()));
    }
}

#[cfg(test)]
fn simultaneous_reasons(cx: &mut App) -> Dashboard {
    let mut input = sample();
    input.data.cash = 10000;
    for (p, value) in input.data.positions.iter_mut().zip([40000, 30000]) {
        p.value = value;
        let q = p.quote.as_mut().unwrap();
        q.peak.as_mut().unwrap().nav = q.nav;
    }
    for a in &mut input.plan.assets {
        a.tolerance_bp = Some(2000);
    }
    input.plan.assets[0].cap_bp = 2500;
    input.plan.assets[1].minimum_yen = 40001;
    let form = Form::new(Some(&input), cx);
    let original = form.values(cx);
    Dashboard {
        history: vec![Entry {
            snapshot: Snapshot {
                version: input.plan.version(),
                revision: 1,
                previous: String::new(),
                as_of: today().to_string(),
                saved_at: 0,
                report: Some(input.calculate(today()).unwrap()),
                input,
            },
            checksum: "test".into(),
        }],
        form,
        page: Page::Rebalance,
        error: String::new(),
        state: Session {
            deposit: Some(field("20000".into(), cx)),
            original,
            ..Default::default()
        },
    }
}

#[gpui::test]
fn contribution_preserves_history_and_draft(cx: &mut gpui::TestAppContext) {
    use gpui::Modifiers;
    let Some(home) = std::env::var_os("ALLOC_TILT_CONTRIBUTION_TEST_HOME") else {
        let home = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ui::contribution::contribution_preserves_history_and_draft",
                "--nocapture",
            ])
            .env("ALLOC_TILT_CONTRIBUTION_TEST_HOME", home.path())
            .env("HOME", home.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    assert_eq!(Some(home), std::env::var_os("HOME"));
    let input = sample();
    let entry = Store::open().unwrap().save(None, input.clone()).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut draft = input.clone();
        draft.data.cash += 1234;
        let mut s = Dashboard::new(cx);
        s.form = Form::new(Some(&draft), cx);
        s.page = Page::Holdings;
        s
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    let before = view.read_with(cx, |s, cx| s.form.values(cx));
    let click = |cx: &mut gpui::VisualTestContext, label: &'static str| {
        let p = cx.debug_bounds(label).unwrap().center();
        cx.simulate_click(p, Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "リバランス");
    click(cx, "追加資金だけで試算");
    click(cx, "追加投資額");
    cx.simulate_input("50000");
    cx.run_until_parked();
    assert!(cx.debug_bounds("追加資金の内訳").is_some());
    cx.simulate_input("x");
    cx.run_until_parked();
    assert!(cx.debug_bounds("追加資金の内訳").is_none());
    click(cx, "通常の表示に戻る");
    assert!(cx.debug_bounds("追加資金だけで試算").is_some());
    view.read_with(cx, |s, cx| {
        assert_eq!(s.history, vec![entry.clone()]);
        assert_eq!(s.form.values(cx), before);
    });
    let mut updated = input;
    updated.data.positions[0].quote = None;
    let latest = Store::open().unwrap().save(Some(&entry), updated).unwrap();
    click(cx, "追加資金だけで試算");
    click(cx, "追加投資額");
    cx.simulate_input("50000");
    cx.run_until_parked();
    assert!(cx.debug_bounds("追加資金の内訳").is_none());
    view.read_with(cx, |s, cx| {
        assert_eq!(s.history.last(), Some(&latest));
        assert_eq!(s.form.values(cx), before);
        assert!(s.state.conflict);
    });
    click(cx, "通常の表示に戻る");
    let path = Store::open().unwrap().path().join("000000000002.json");
    let backup = path.with_extension("bak");
    std::fs::rename(&path, &backup).unwrap();
    click(cx, "追加資金だけで試算");
    assert!(cx.debug_bounds("追加投資額").is_none());
    std::fs::rename(&backup, &path).unwrap();
    click(cx, "再試行");
    assert!(cx.debug_bounds("追加資金だけで試算").is_some());
}
