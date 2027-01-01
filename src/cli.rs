use alloc_tilt::*;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

pub fn run(args: &[String], demo: bool) -> Result<Value> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["sample"] => return Ok(json!(sample())),
        ["calculate"] => {
            let i: Input = serde_json::from_reader(std::io::stdin().lock())?;
            return Ok(json!(i.calculate(today())?));
        }
        ["--help"] => {
            return Ok(
                json!({"commands":["[--demo] [--smoke-test]","sample","calculate < input","--demo init","show","template","validate < update","import < update","history","replay N"]}),
            );
        }
        _ => {}
    }
    // Do not take a snapshot until the producer has finished writing stdin.
    let pending: Option<Update> = match args.as_slice() {
        ["validate" | "import"] => Some(serde_json::from_reader(std::io::stdin().lock())?),
        _ => None,
    };
    let store = Store::open(demo)?;
    if args == ["init"] && demo {
        return Ok(json!(store.save(None, sample())?));
    }
    let history = store.load()?;
    if args == ["history"] {
        return Ok(json!(history.iter().map(|e|json!({"revision":e.snapshot.revision,"as_of":e.snapshot.as_of,"total":e.snapshot.report.total})).collect::<Vec<_>>()));
    }
    let last = history.last().context("先に画面で設定を保存してください")?;
    let s = &last.snapshot;
    match args.as_slice() {
        ["show"] => Ok(json!({"entry":last,"stale":s.input.calculate(today()).is_err()})),
        ["template"] => Ok(json!(Update {
            demo,
            checksum: last.checksum.clone(),
            revision: s.revision,
            data: s.input.data.clone()
        })),
        ["replay", n] => Ok(json!(
            history
                .iter()
                .find(|e| n == &e.snapshot.revision.to_string())
                .context("履歴がありません")?
        )),
        ["validate" | "import"] => {
            let update = pending.context("更新データが必要です")?;
            ensure!(
                update.revision == s.revision
                    && update.demo == demo
                    && update.checksum == last.checksum,
                "古い版です。template を再取得してください"
            );
            let input = Input {
                plan: s.input.plan.clone(),
                data: update.data,
            };
            input.check_update(Some(last))?;
            if args == ["validate"] {
                Ok(json!(input.calculate(today())?))
            } else {
                Ok(json!(store.save(Some(last), input)?))
            }
        }
        _ => bail!("コマンドを確認してください。--help で一覧を表示します"),
    }
}

pub fn public_error(e: &anyhow::Error) -> String {
    if e.chain().count() > 1
        && (e.downcast_ref::<serde_json::Error>().is_some()
            || e.downcast_ref::<rustix::io::Errno>().is_some()
            || e.downcast_ref::<std::io::Error>().is_some())
    {
        e.to_string()
    } else if let Some(err) = e.downcast_ref::<serde_json::Error>() {
        format!(
            "JSON の項目、型または構文を確認してください（{} 行 {} 列）",
            err.line(),
            err.column()
        )
    } else if e.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::LOOP) {
        "履歴にシンボリックリンクが含まれています。保存先のファイルを確認してください".into()
    } else if e.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::EXIST) {
        "履歴が変更されました。再読み込みしてください".into()
    } else if e.downcast_ref::<std::io::Error>().is_some()
        || e.downcast_ref::<rustix::io::Errno>().is_some_and(|v| {
            matches!(
                *v,
                rustix::io::Errno::ACCESS | rustix::io::Errno::PERM | rustix::io::Errno::ROFS
            )
        })
    {
        "入出力に失敗しました。保存先と権限を確認してください".into()
    } else {
        format!("{e:#}")
    }
}

#[test]
fn distinguish_input_from_corrupt_history() {
    let error = serde_json::from_str::<Update>("").unwrap_err();
    let failure = anyhow::Error::new(error)
        .context("履歴 2 を読み込めません")
        .context("追記後の確認に失敗しました。再実行前に履歴を確認してください");
    assert!(public_error(&failure).starts_with("追記後"));
    assert!(
        public_error(&anyhow::Error::new(rustix::io::Errno::LOOP)).contains("シンボリックリンク")
    );
}
