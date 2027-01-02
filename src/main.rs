mod chart;
mod cli;
mod cli_install;
use std::io::Write;
mod field;
mod form;
mod ui;
mod update;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};

fn main() -> std::process::ExitCode {
    let Ok(args) = std::env::args_os()
        .skip(1)
        .map(|v| v.into_string())
        .collect::<Result<Vec<_>, _>>()
    else {
        let _ = writeln!(
            std::io::stderr(),
            "{}",
            serde_json::json!({"error":"引数には UTF-8 の文字列を指定してください"})
        );
        return std::process::ExitCode::FAILURE;
    };
    if !args.is_empty() {
        match cli::run(&args) {
            Ok(v) => {
                let mut output = std::io::stdout().lock();
                if writeln!(output, "{v}")
                    .and_then(|_| output.flush())
                    .is_err()
                {
                    let saved = args[0] == "import" || args[0] == "backfill" && args.len() == 2;
                    let message = if saved {
                        "結果を出力できません。再実行前に history と show を確認してください"
                    } else {
                        "結果を出力できません。出力先を確認して再実行してください"
                    };
                    let _ = writeln!(
                        std::io::stderr(),
                        "{}",
                        serde_json::json!({"error":message,"saved":saved})
                    );
                    return std::process::ExitCode::FAILURE;
                }
            }
            Err(e) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "{}",
                    serde_json::json!({"error":cli::public_error(&e)})
                );
                return std::process::ExitCode::FAILURE;
            }
        }
        return std::process::ExitCode::SUCCESS;
    }
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            field::bind(cx);
            let bounds = Bounds::centered(None, size(px(1100.), px(780.)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    window_min_size: Some(size(px(640.), px(600.))),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title("Alloc Tilt");
                    cx.new(|cx| ui::Dashboard::new(cx))
                },
            );
            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("ウィンドウを開けませんでした。{error}");
                    cx.update(|cx| cx.quit());
                    std::process::exit(1);
                }
                cx.update(|_| update::start());
            })
            .detach();
            cx.activate(true);
        });
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod fixtures {
    use alloc_tilt::*;
    include!("../tests/support/fixtures.rs");
}
