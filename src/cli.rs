use alloc_tilt::*;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

fn contribution_help() -> String {
    format!(
        "input（calculate と同じオブジェクト）と deposit_yen（1〜{MAX}円の正の整数）を指定してください。入金後の総資産も{MAX}円以下にしてください"
    )
}

fn balances(i: &Input) -> Value {
    let total = i.total();
    if total.is_none() {
        return Value::Null;
    }
    json!(
        i.balances()
            .into_iter()
            .map(|(a, v, bp, base)| (a, v, (total != Some(0)).then_some(bp), base))
            .collect::<Vec<_>>()
    )
}
fn include_strategy(result: &mut Value, i: &Input) {
    if i.plan.schedule.is_some() {
        result["base_bp"] = json!(i.total().map(|t| i.plan.base_bps(t)));
    }
    if i.data.missing() || !i.plan.assets.iter().any(|a| a.minimum_yen > 0) {
        return;
    }
    let minimums = i
        .plan
        .assets
        .iter()
        .zip(i.balances())
        .filter(|(a, _)| a.minimum_yen > 0)
        .map(|(a, (_, value, _, _))| {
            json!({
                "asset": a.name,
                "minimum_yen": a.minimum_yen,
                "shortfall_yen": a.minimum_yen.saturating_sub(value)
            })
        })
        .collect::<Vec<_>>();
    result["minimums"] = Value::Array(minimums);
}
fn evaluation(i: &Input) -> Result<Value> {
    anyhow::ensure!(
        i.plan.strategy == Strategy::Weighted,
        "現行の weighted 形式を指定してください"
    );
    let mut result = match i.evaluate(today())? {
        Some(r) => json!(r),
        None => {
            json!({"report":null,"total":i.total(),"balances":balances(i),"reason":i.unavailable(today())})
        }
    };
    include_strategy(&mut result, i);
    Ok(result)
}
pub fn run(args: &[String]) -> Result<Value> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["simulate"] => {
            let s: Scenario = serde_json::from_reader(std::io::stdin().lock())?;
            return Ok(json!(s.input.simulate(today(), &s.shocks)?));
        }
        ["contribute"] => {
            let request: ContributionRequest = serde_json::from_reader(std::io::stdin().lock())
                .map_err(|e| {
                    if e.line() == 0 {
                        return anyhow::anyhow!(contribution_help());
                    }
                    anyhow::anyhow!(
                        "JSON の{}行{}列を確認してください。{}",
                        e.line(),
                        e.column(),
                        contribution_help()
                    )
                })?;
            return Ok(json!(request.calculate(today())?));
        }
        ["calculate"] => {
            let i: Input = serde_json::from_reader(std::io::stdin().lock())?;
            return evaluation(&i);
        }
        ["--help"] => {
            return Ok(
                json!({"commands":["calculate < input","contribute < request","simulate < scenario","show","template","validate < update","import < update","history","replay N","backfill < csv","backfill CONFIRMATION < csv","backfill [CONFIRMATION] --choices choices.json < csv"],"backfill_choices":"review の各 id に対し、集計なら exclude、明細なら include を action に指定した JSON 配列を渡してください。daily_totals を確認し、同じ選択と CSV で確定します。","contribute":contribution_help()}),
            );
        }
        ["backfill", rest @ ..] => {
            use std::io::Read;
            let (token, path) = match rest {
                [] => (None, None),
                [token] if *token != "--choices" => (Some(*token), None),
                ["--choices", path] => (None, Some(*path)),
                [token, "--choices", path] => (Some(*token), Some(*path)),
                _ => bail!("backfill [確認値] [--choices 選択.json] < CSV"),
            };
            let choices: Vec<FieldChoice> = if let Some(path) = path {
                use std::os::unix::fs::OpenOptionsExt;
                let file = std::fs::File::options()
                    .read(true)
                    .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
                    .open(path)
                    .context("選択ファイルを開けません")?;
                ensure!(
                    file.metadata()?.is_file(),
                    "選択には JSON ファイルを指定してください"
                );
                let mut bytes = vec![];
                file.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
                ensure!(
                    bytes.len() <= 16 * 1024 * 1024,
                    "選択ファイルが大きすぎます"
                );
                serde_json::from_slice(&bytes)
                    .context("選択は id と action（include または exclude）の配列です")?
            } else {
                vec![]
            };
            let mut csv = String::new();
            std::io::stdin()
                .take(4 * 1024 * 1024 + 1)
                .read_to_string(&mut csv)
                .context("UTF-8 の CSV を指定してください")?;
            let store = Store::open()?;
            return if let Some(token) = token {
                Ok(json!({"added":store.backfill_with_choices(&csv,token,&choices)?}))
            } else {
                Ok(json!(store.preview_with_choices(&csv, &choices)?))
            };
        }
        ["show" | "template" | "history" | "validate" | "import"] | ["replay", _] => {}
        _ => bail!("コマンドを確認してください。--help で一覧を表示します"),
    }
    // Do not take a snapshot until the producer has finished writing stdin.
    let pending: Option<Update> = match args.as_slice() {
        ["validate" | "import"] => Some(serde_json::from_reader(std::io::stdin().lock())?),
        _ => None,
    };
    // An older read-only installation may not allow creation of the
    // initialization receipt. Reopen without creation for queries only.
    let store = match Store::open() {
        Err(e)
            if args != ["import"]
                && (e.downcast_ref::<rustix::io::Errno>().is_some_and(|v| {
                    matches!(
                        *v,
                        rustix::io::Errno::ACCESS
                            | rustix::io::Errno::PERM
                            | rustix::io::Errno::ROFS
                    )
                }) || e
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|v| v.kind() == std::io::ErrorKind::PermissionDenied)) =>
        {
            Store::open_existing()?
        }
        other => other?,
    };
    let (history, batches) = store.records()?;
    if args == ["history"] {
        let mut rows=history.iter().map(|e|{
            let s=&e.snapshot;
            json!({"revision":s.revision,"as_of":s.as_of,"evaluation_date":(!s.input.data.missing()).then_some(evaluation_day(s)),"saved_at":s.saved_at,"total":s.input.total()})
        }).collect::<Vec<_>>();
        for batch in batches {
            for day in batch.days {
                rows.push(json!({"revision":null,"as_of":day.date,"evaluation_date":day.date,"saved_at":batch.saved_at,"total":day.total(),"values":day.values}));
            }
        }
        rows.sort_by(|a, b| {
            fn key(row: &Value) -> (Option<&str>, Option<i64>, Option<u64>) {
                (
                    row["evaluation_date"]
                        .as_str()
                        .or_else(|| row["as_of"].as_str()),
                    row["saved_at"].as_i64(),
                    row["revision"].as_u64(),
                )
            }
            key(a).cmp(&key(b))
        });
        return Ok(json!(rows));
    }
    let last = history.last().context("先に画面で設定を保存してください")?;
    let s = &last.snapshot;
    ensure!(
        !s.input.data.missing() || !matches!(args.as_slice(), ["template" | "validate" | "import"]),
        "配分設定のみです。画面で保有資産を登録してください"
    );
    match args.as_slice() {
        ["show"] => {
            let day = today();
            let current = s.current_report(day);
            let report = current.as_deref().ok();
            let reason = current.as_ref().err();
            let mut result = json!({"revision":s.revision,"input":s.input.current(),"stale":reason.is_some() && s.stale(day),"allocation_only":s.input.data.missing(),"reason":reason,"total":s.input.total(),"balances":balances(&s.input),"report":report});
            include_strategy(&mut result, &s.input);
            if let Some(r) = report {
                let mut buys = 0;
                let mut sales = 0;
                let rows=r.rows.iter().map(|row|{
let action=match (row.asset==CASH,row.trade.signum()){
(_,0)=>"調整不要",(true,1)=>"残高増",(true,_)=>"残高減",(_,1)=>{buys+=row.trade;"買い増し"},_=>{sales-=row.trade;"売却"}};
let change=history.iter().rev().nth(1).and_then(|prev|s.input.change(&prev.snapshot.input,&row.asset));
let mut item=json!({"asset":row.asset,"value":row.value,"target":row.target,"action":action,"yen":row.trade.unsigned_abs(),"change":change});
if let Some(t)=&row.tolerance {item["tolerance"]=json!(t);}
item
}).collect::<Vec<_>>();
                result["rebalance"] = json!({"rows":rows,"buy":buys,"sell":sales});
                if let Some(decision) = r.rebalance {
                    result["rebalance"]["decision"] = json!(decision);
                }
                result["entry"] = json!(last)
            }
            Ok(result)
        }
        ["template"] => Ok(json!(Update {
            demo: false,
            checksum: last.checksum.clone(),
            revision: s.revision,
            data: s.input.current().data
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
                update.revision == s.revision && !update.demo && update.checksum == last.checksum,
                "古い版です。template を再取得してください"
            );
            let input = Input {
                plan: s.input.current().plan,
                data: update.data,
            };
            input.check_backfill_date(&batches)?;
            input.check_history(&history)?;
            if args == ["validate"] {
                evaluation(&input)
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

#[test]
fn zero_value_has_no_current_percentage() {
    let mut i = crate::fixtures::weighted_sample();
    i.data.cash = 0;
    for p in &mut i.data.positions {
        p.value = 0;
    }
    let summary = evaluation(&i).unwrap();
    assert!(summary["report"].is_null());
    assert!(
        summary["balances"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a[2].is_null())
    );
}
