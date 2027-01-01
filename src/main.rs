mod chart;
mod cli;
use std::io::Write;
mod field;
mod form;
mod ui;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};

fn main() -> std::process::ExitCode {
    let Ok(mut args) = std::env::args_os()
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
    let demo = args.first().is_some_and(|a| a == "--demo");
    if demo {
        args.remove(0);
    }
    let smoke = args == ["--smoke-test"];
    if !args.is_empty() && !smoke {
        match cli::run(&args, demo) {
            Ok(v) => {
                let mut output = std::io::stdout().lock();
                if writeln!(output, "{v}")
                    .and_then(|_| output.flush())
                    .is_err()
                {
                    let saved = matches!(args[0].as_str(), "init" | "import");
                    let _ = writeln!(
                        std::io::stderr(),
                        "{}",
                        serde_json::json!({"error":"結果を出力できません。再実行前に history と show を確認してください","saved":saved})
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
                    if smoke {
                        window.on_next_frame(|window, _| {
                            window.on_next_frame(|window, _| {
                                println!("GPUI reached the second frame");
                                window.remove_window();
                            });
                        });
                    }
                    cx.new(|cx| ui::Dashboard::new(demo, cx))
                },
            );
            cx.spawn(async move |cx| {
                if let Err(error) = opening.await {
                    eprintln!("ウィンドウを開けませんでした。{error}");
                    cx.update(|cx| cx.quit());
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
    std::process::ExitCode::SUCCESS
}
