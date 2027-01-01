mod cli;
mod field;
mod form;
mod ui;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};

fn main() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let demo = args.first().is_some_and(|a| a == "--demo");
    if demo {
        args.remove(0);
    }
    let smoke = args == ["--smoke-test"];
    if !args.is_empty() && !smoke {
        match cli::run(&args, demo) {
            Ok(v) => println!("{v}"),
            Err(e) => {
                eprintln!("{}", serde_json::json!({"error":format!("{e:#}")}));
                std::process::exit(1)
            }
        }
        return;
    }
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            field::bind(cx);
            let bounds = Bounds::centered(None, size(px(1100.), px(780.)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |window, cx| {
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
}
