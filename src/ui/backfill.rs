use super::*;
use crate::field::{TextInput, field};
use anyhow::Context as _;
use gpui::Entity;
use std::io::Read;

type InputField = Entity<TextInput>;
pub(super) struct Manual {
    pub(super) scroll: gpui::ScrollHandle,
    date: InputField,
    rows: Vec<[InputField; 3]>,
}
impl Manual {
    fn new(cx: &mut App) -> Self {
        let mut m = Self {
            scroll: Default::default(),
            date: field(String::new(), cx),
            rows: vec![],
        };
        m.add(cx);
        m
    }
    fn add(&mut self, cx: &mut App) {
        self.rows
            .push(std::array::from_fn(|_| field(String::new(), cx)));
    }
    pub(super) fn reveal(&self, w: &Window, cx: &App) {
        crate::form::reveal_input(
            std::iter::once(&self.date).chain(self.rows.iter().flatten()),
            &self.scroll,
            w,
            cx,
        );
    }
    fn csv(&self, cx: &App) -> Result<String> {
        let mut csv = String::from("日付,資産名,評価額,商品名");
        for row in &self.rows {
            csv.push('\n');
            for (i, f) in std::iter::once(&self.date).chain(row).enumerate() {
                let v = &f.read(cx).content;
                anyhow::ensure!(!v.contains(['\r', '\n']), "改行を含む入力は使えません");
                if i != 0 {
                    csv.push(',');
                }
                csv.push('"');
                csv.push_str(&v.replace('"', "\"\""));
                csv.push('"');
            }
        }
        Ok(csv)
    }
}
pub(super) struct Review {
    csv: String,
    path: Option<std::path::PathBuf>,
    field: Option<usize>,
    plan: Backfill,
    page: usize,
}
fn breakdown(day: &Day) -> Div {
    let mut panel = stack().gap_1().child(
        line()
            .justify_between()
            .child(day.date.clone())
            .child(day.total().map(money).unwrap_or_else(|| "合計不明".into())),
    );
    for v in &day.values {
        let product = v
            .product
            .as_ref()
            .map(|s| format!("（{s}）"))
            .unwrap_or_default();
        panel = panel.child(
            line()
                .justify_between()
                .child(muted(format!("{}{product}", v.asset)))
                .child(muted(v.yen.map(money).unwrap_or_else(|| "未入力".into()))),
        );
    }
    panel
}
fn recorded(ts: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(ts)
        .ok()
        .and_then(|v| v.checked_add(time::Duration::hours(9)))
        .map(|v| format!("記録 {} {:02}:{:02} JST", v.date(), v.hour(), v.minute()))
        .unwrap_or_default()
}
struct Point<'a> {
    date: &'a str,
    saved: i64,
    revision: Option<usize>,
    day: Option<&'a Day>,
    total: Option<u64>,
}
impl Dashboard {
    pub(super) fn timeline_count(&self) -> usize {
        self.history.len()
            + self
                .state
                .batches
                .iter()
                .map(|b| b.days.len())
                .sum::<usize>()
    }
    fn timeline(&self) -> Vec<Point<'_>> {
        let mut rows = self
            .history
            .iter()
            .map(|e| {
                let s = &e.snapshot;
                Point {
                    date: evaluation_day(s),
                    saved: s.saved_at,
                    revision: Some(s.revision),
                    day: None,
                    total: s.input.total(),
                }
            })
            .collect::<Vec<_>>();
        for batch in &self.state.batches {
            for day in &batch.days {
                rows.push(Point {
                    date: &day.date,
                    saved: batch.saved_at,
                    revision: None,
                    day: Some(day),
                    total: day.total(),
                });
            }
        }
        rows.sort_by_key(|r| (r.date, r.saved, r.revision));
        rows.reverse();
        rows
    }
    pub(super) fn trend(&self, cx: &mut Context<Self>) -> Div {
        let mut rows = self.timeline();
        rows.retain(|r| r.day.is_some() || r.total.is_some());
        graphs::trend(
            rows.iter()
                .take(12)
                .rev()
                .map(|r| {
                    (
                        r.date,
                        r.total,
                        r.revision
                            .map(|v| format!("#{v}"))
                            .unwrap_or_else(|| "過去分".into()),
                    )
                })
                .collect(),
            self.state.viewport.is_some_and(|v| v.width < px(900.)),
            &self.state,
            cx,
        )
    }
    fn prepare(&mut self, csv: String) -> Result<()> {
        self.prepare_choices(csv, None, &[])
    }
    fn prepare_choices(
        &mut self,
        csv: String,
        path: Option<std::path::PathBuf>,
        choices: &[FieldChoice],
    ) -> Result<()> {
        let store = self.current_store()?;
        let (entries, batches) = store.records()?;
        anyhow::ensure!(
            entries == self.history && batches == self.state.batches,
            "履歴が変わりました。「履歴」を開き直して再確認してください"
        );
        let mut plan = store.preview_with_choices(&csv, choices)?;
        if self.state.manual.is_some() {
            plan.columns.clear();
            for e in &mut plan.errors {
                if let Some((row, reason)) = e.split_once("行目　")
                    && let Ok(n) = row.parse::<usize>()
                {
                    *e = format!("{}行目　{reason}", n - 1);
                }
            }
        }
        let field = plan.review.iter().position(|f| f.action.is_none());
        self.state.review = Some(Review {
            csv,
            path,
            field,
            plan,
            page: 0,
        });
        Ok(())
    }
    fn read_csv(&mut self, path: &std::path::Path) -> Result<()> {
        self.prepare_choices(Self::load_csv(path)?, Some(path.to_owned()), &[])
    }
    fn load_csv(path: &std::path::Path) -> Result<String> {
        use std::os::unix::fs::OpenOptionsExt;
        let f = std::fs::File::options()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(path)?;
        anyhow::ensure!(f.metadata()?.is_file(), "CSV ファイルを選んでください");
        let mut csv = String::new();
        f.take(4 * 1024 * 1024 + 1)
            .read_to_string(&mut csv)
            .context("UTF-8 の CSV を選んでください")?;
        Ok(csv)
    }
    fn choose_field(&self, r: &Review, index: usize, cx: &mut Context<Self>) -> Div {
        let item = &r.plan.review[index];
        let count = r.plan.review.len();
        let pending = r.plan.review.iter().filter(|f| f.action.is_none()).count();
        let manual = usize::from(self.state.manual.is_some());
        let position = item.column.map_or_else(
            || format!("{}行目", item.values[0].row - manual),
            |c| format!("{c}列目（全{}日分）", item.values.len()),
        );
        let status = match item.action {
            None => "未選択",
            Some(FieldAction::Include) => "明細として取り込む",
            Some(FieldAction::Exclude) => "集計として除外",
        };
        let mut nav = line().gap_2().child(button("← 戻る", cx, |s, _| {
            s.state.review = None;
            Ok(())
        }));
        for (label, target) in [
            ("前の欄", index.checked_sub(1)),
            ("次の欄", (index + 1 < count).then_some(index + 1)),
        ] {
            if let Some(target) = target {
                nav = nav.child(button(label, cx, move |s, _| {
                    if let Some(r) = s.state.review.as_mut() {
                        r.field = Some(target);
                        r.page = 0;
                    }
                    Ok(())
                }));
            }
        }
        let mut view = card()
            .child(title(format!(
                "集計か明細かを確認　{} / {count}",
                index + 1
            )))
            .child(nav)
            .child(muted(
                "合計や小計は除外してください。明細と一緒に取り込むと二重に加算されます。",
            ))
            .child(format!("{position}　{}", item.asset));
        if let Some(product) = &item.product {
            view = view.child(format!("商品名　{product}"));
        }
        view = view.child(format!("選択　{status}　　残り{pending}件"));
        let mut actions = line().gap_1().flex_wrap();
        for (label, action) in [
            ("集計として除外", FieldAction::Exclude),
            ("明細として取り込む", FieldAction::Include),
        ] {
            actions = actions.child(button(label, cx, move |s, _| {
                let r = s.state.review.as_mut().context("再確認してください")?;
                r.plan.confirmation = None;
                r.plan.review[index].action = Some(action);
                Ok(())
            }));
        }
        view = view.child(actions);
        for v in item.values.iter().skip(r.page * 10).take(10) {
            view = view.child(
                line()
                    .justify_between()
                    .child(format!("{}行目　{}", v.row - manual, v.date))
                    .child(v.yen.map(money).unwrap_or_else(|| "未入力".into())),
            );
        }
        if item.values.len() > 10 {
            view = view.child(pager(r.page, item.values.len(), cx, true));
        }
        if pending == 0 {
            view = view.child(button("日別合計を確認", cx, |s, _| {
                let r = s.state.review.as_ref().context("再確認してください")?;
                s.prepare_choices(r.csv.clone(), r.path.clone(), &r.plan.choices())
            }));
        }
        view
    }
    fn review(&self, r: &Review, cx: &mut Context<Self>) -> Div {
        if let Some(index) = r.field {
            return self.choose_field(r, index, cx);
        }
        let mut view = card()
            .child(title(format!("過去の評価額　{}日分", r.plan.days.len())))
            .child(muted(
                "現在の保有・設定は変わりません。空欄がある日の合計は不明です。",
            ))
            .child(line().child(button("← 戻る", cx, |s, _| {
                s.state.review = None;
                Ok(())
            })));
        if !r.plan.review.is_empty() {
            let n = r
                .plan
                .review
                .iter()
                .filter(|f| f.action == Some(FieldAction::Exclude))
                .count();
            view = view
                .child(format!(
                    "選択後の合計　集計として除外 {n}件　明細として取り込み {}件",
                    r.plan.review.len() - n
                ))
                .child(button("選択を見直す", cx, |s, _| {
                    if let Some(r) = s.state.review.as_mut() {
                        r.field = Some(0);
                        r.page = 0;
                        r.plan.confirmation = None;
                    }
                    Ok(())
                }));
        }
        for col in &r.plan.columns {
            view = view.child(muted(col.clone()));
        }
        if !r.plan.errors.is_empty() {
            view = view.child(format!(
                "{}件のエラー・保存できません（先頭20件）",
                r.plan.errors.len()
            ));
            for e in r.plan.errors.iter().take(20) {
                view = view.child(div().text_color(rgb(0x994114)).child(e.clone()));
            }
        }
        for day in r.plan.days.iter().skip(r.page * 10).take(10) {
            view = view.child(breakdown(day));
        }
        view = view.child(pager(r.page, r.plan.days.len(), cx, true));
        if r.plan.confirmation.is_some() {
            view = view.child(line().child(button("✓ 全件を追加", cx, |s, cx| {
                let r = s.state.review.take().context("再確認してください")?;
                if let Some(path) = &r.path {
                    anyhow::ensure!(
                        Self::load_csv(path)? == r.csv,
                        "CSVが変更されました。ファイルを選び直してください"
                    );
                } else if let Some(m) = &s.state.manual {
                    anyhow::ensure!(
                        m.csv(cx)? == r.csv,
                        "入力が変更されました。再確認してください"
                    );
                }
                let n = s.current_store()?.backfill_with_choices(
                    &r.csv,
                    r.plan
                        .confirmation
                        .as_deref()
                        .context("入力を確認してください")?,
                    &r.plan.choices(),
                )?;
                s.state.manual = None;
                s.navigate(4, cx);
                s.state.notice = format!("{n}日分を追加しました");
                Ok(())
            })));
        }
        view
    }
    pub(super) fn history_view(&self, cx: &mut Context<Self>) -> (i32, Div) {
        if let Some(r) = &self.state.review {
            let key = r
                .field
                .map_or(12 + r.page, |n| 2_000_000 + n * 10_001 + r.page);
            return (key as i32, self.review(r, cx));
        }
        if let Some(m) = &self.state.manual {
            let mut panel = card()
                .child(title("過去の評価額"))
                .child(muted("評価日　YYYY-MM-DD"))
                .child(m.date.clone())
                .child(muted("資産名 ／ 評価額（円） ／ 商品名（任意）"));
            for (n, row) in m.rows.iter().enumerate() {
                let mut d = line().gap_1().child(muted((n + 1).to_string()));
                for f in row {
                    d = d.child(div().flex_1().min_w(px(80.)).child(f.clone()));
                }
                if m.rows.len() > 1 {
                    d = d.child(button(format!("− {}", n + 1), cx, move |s, _| {
                        if let Some(m) = &mut s.state.manual {
                            m.rows.remove(n);
                        }
                        Ok(())
                    }));
                }
                panel = panel.child(d);
            }
            return (
                11,
                panel
                    .child(muted("空欄は未入力、0円は 0 と入力します。"))
                    .child(
                        line()
                            .child(button("＋ 資産", cx, |s, cx| {
                                if let Some(m) = &mut s.state.manual {
                                    m.add(cx);
                                }
                                Ok(())
                            }))
                            .child(button("確認 →", cx, |s, cx| {
                                s.prepare(
                                    s.state
                                        .manual
                                        .as_ref()
                                        .context("入力してください")?
                                        .csv(cx)?,
                                )
                            }))
                            .child(button("取消", cx, |s, _| {
                                s.state.manual = None;
                                Ok(())
                            })),
                    ),
            );
        }
        let mut view = card()
            .child(
                line()
                    .child(button("＋ 手入力", cx, |s, cx| {
                        s.state.manual = Some(Manual::new(cx));
                        s.state.notice.clear();
                        Ok(())
                    }))
                    .child(button("⇩ CSV", cx, |s, cx| {
                        s.state.notice.clear();
                        let selection = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("CSVを確認".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            let result = selection.await;
                            let _ = this.update(cx, |s, cx| {
                                if matches!(s.page, Page::History)
                                    && s.state.manual.is_none()
                                    && s.state.review.is_none()
                                {
                                    match result {
                                        Ok(Ok(paths)) => {
                                            if let Some(path) = paths.and_then(|mut p| p.pop())
                                                && let Err(e) = s.read_csv(&path)
                                            {
                                                s.error = format!("{e:#}")
                                            }
                                        }
                                        _ => s.error = "ファイルを選択できませんでした".into(),
                                    }
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                        Ok(())
                    })),
            )
            .child(muted(
                "CSV　日付,株式,現金  または  日付,資産名,評価額。合計列は除いてください。",
            ))
            .child(self.state.notice.clone());
        let rows = self.timeline();
        let max = rows
            .iter()
            .filter_map(|r| r.total)
            .max()
            .unwrap_or(1)
            .max(1);
        let page = self.state.history_page;
        view = view.child(pager(page, rows.len(), cx, false));
        for r in rows.into_iter().skip(page * 10).take(10) {
            let mut item = stack()
                .gap_1()
                .border_t_1()
                .border_color(rgb(0xdbe5e5))
                .pt_2();
            if let Some(day) = r.day {
                item = item.child(breakdown(day));
            }
            if let Some(rev) = r.revision {
                let s = &self.history[rev - 1].snapshot;
                let kind = if s.input.data.missing() {
                    "配分のみ"
                } else if s.report.is_some() {
                    "試算済み"
                } else {
                    "評価額のみ"
                };
                item = item.child(
                    line()
                        .child(button(format!("{}　#{rev}", r.date), cx, move |s, _| {
                            s.page = Page::Detail(rev - 1);
                            Ok(())
                        }))
                        .child(muted(kind))
                        .when_some(r.total, |v, n| v.child(money(n))),
                );
            }
            if let Some(n) = r.total {
                item = item.child(bar((n as u128 * 10000 / max as u128) as u64, 0x81989e));
            }
            view = view.child(item.child(muted(recorded(r.saved))));
        }
        (1000000 + page as i32, view)
    }
}
fn pager(page: usize, len: usize, cx: &mut Context<Dashboard>, review: bool) -> Div {
    let mut d = line().child(muted(format!(
        "{}件　{} / {}",
        len,
        page + 1,
        len.div_ceil(10).max(1)
    )));
    for (label, next) in [
        ("← 前", page.checked_sub(1)),
        ("次 →", ((page + 1) * 10 < len).then_some(page + 1)),
    ] {
        if let Some(n) = next {
            d = d.child(button(label, cx, move |s, _| {
                if review {
                    if let Some(r) = &mut s.state.review {
                        r.page = n;
                    }
                } else {
                    s.state.history_page = n;
                }
                Ok(())
            }));
        }
    }
    d
}

#[cfg(test)]
#[gpui::test]
fn isolated_gui(cx: &mut gpui::TestAppContext) {
    if std::env::var_os("ALLOC_TILT_TEST_GUI").is_none() {
        let home = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "ui::backfill::isolated_gui", "--nocapture"])
            .env("ALLOC_TILT_TEST_GUI", home.path())
            .env("HOME", home.path())
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            home.path()
                .join("Library/Application Support/Alloc Tilt/portfolio")
                .is_dir()
        );
        return;
    }
    assert_eq!(
        std::env::var_os("HOME"),
        std::env::var_os("ALLOC_TILT_TEST_GUI")
    );
    let (view, cx) = cx.add_window_view(|_, cx| {
        crate::field::bind(cx);
        let mut s = Dashboard::new(cx);
        s.navigate(4, cx);
        s
    });
    cx.simulate_resize(gpui::size(px(640.), px(600.)));
    cx.run_until_parked();
    let click = |cx: &mut gpui::VisualTestContext, name: &'static str| {
        let p = cx.debug_bounds(name).unwrap().center();
        assert!(p.x < px(640.) && p.y < px(600.), "{name} {p:?}");
        cx.simulate_click(p, Default::default());
        cx.run_until_parked();
    };
    click(cx, "＋ 手入力");
    for (i, v) in ["2001/1/2", "株式", "0"].into_iter().enumerate() {
        let p = view.read_with(cx, |s, cx| {
            let m = s.state.manual.as_ref().unwrap();
            let f = if i == 0 { &m.date } else { &m.rows[0][i - 1] };
            f.read(cx).last_bounds.unwrap().center()
        });
        if i == 0 {
            cx.simulate_click(p, Default::default());
        } else {
            cx.simulate_keystrokes("tab");
        }
        cx.simulate_input(v);
        cx.run_until_parked();
    }
    view.update(cx, |s, cx| {
        s.navigate(0, cx);
        s.reload(cx).unwrap();
        s.navigate(4, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "確認 →");
    assert!(Store::open().unwrap().records().unwrap().1.is_empty());
    click(cx, "✓ 全件を追加");
    view.read_with(cx, |s, _| {
        assert!(s.history.is_empty());
        assert_eq!(s.timeline()[0].total, Some(0));
    });
    let path = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join("test.csv");
    std::fs::write(&path, "日付,株式\n2000/2/1,5").unwrap();
    view.update(cx, |s, cx| {
        s.read_csv(&path).unwrap();
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "✓ 全件を追加");
    view.read_with(cx, |s, _| {
        assert_eq!(s.timeline()[1].total, Some(5));
    });
    let csv = "日付,株,Total Return,Total U.S. Stock（株・投信）\n2000/2/2,100,200,300";
    std::fs::write(&path, csv).unwrap();
    view.update(cx, |s, cx| {
        s.read_csv(&path).unwrap();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("✓ 全件を追加").is_none());
    click(cx, "明細として取り込む");
    assert!(cx.debug_bounds("日別合計を確認").is_none());
    click(cx, "次の欄");
    click(cx, "集計として除外");
    click(cx, "日別合計を確認");
    view.read_with(cx, |s, _| {
        let plan = &s.state.review.as_ref().unwrap().plan;
        assert_eq!(plan.days[0].total(), Some(300));
        assert!(plan.confirmation.is_some());
    });
    click(cx, "選択を見直す");
    click(cx, "集計として除外");
    view.read_with(cx, |s, _| {
        assert!(s.state.review.as_ref().unwrap().plan.confirmation.is_none());
    });
    click(cx, "日別合計を確認");
    view.read_with(cx, |s, _| {
        assert_eq!(
            s.state.review.as_ref().unwrap().plan.days[0].total(),
            Some(100)
        );
    });
    std::fs::write(&path, csv.replace("100", "101")).unwrap();
    click(cx, "✓ 全件を追加");
    assert_eq!(Store::open().unwrap().records().unwrap().1.len(), 2);
}
