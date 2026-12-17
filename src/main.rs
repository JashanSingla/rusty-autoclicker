mod autoclick;
mod config;
mod control;
mod input;
mod ui;

use gpui::Focusable;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use ui::AutoClickApp;

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(cmd) = args.next() {
        match cmd.as_str() {
            "--toggle-pause" => {
                if let Err(e) = control::send_command(control::ControlCommand::TogglePause) {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                return;
            }
            "--stop" => {
                if let Err(e) = control::send_command(control::ControlCommand::Stop) {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                return;
            }
            "--start" => {
                if let Err(e) = control::send_command(control::ControlCommand::Start) {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
                return;
            }
            "--help" | "-h" => {
                println!("Rusty Autoclicker");
                println!("  --toggle-pause   Toggle pause/resume in running instance");
                println!("  --stop           Stop clicking in running instance");
                println!("  --start          Start clicking in running instance");
                println!();
                println!(
                    "GNOME Wayland tip: bind a custom keyboard shortcut to this binary with --toggle-pause / --stop"
                );
                println!();
                println!("Packaging:");
                println!("  scripts/package-appimage.sh");
                println!("  scripts/package-deb.sh");
                return;
            }
            _ => {
                eprintln!("Unknown argument: {cmd}");
                std::process::exit(2);
            }
        }
    }

    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(940.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Rusty Autoclicker".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(760.), px(620.))),
                is_movable: true,
                is_resizable: true,
                is_minimizable: true,
                // Use client decorations so we can guarantee visible min/max/close controls
                // and drag/resize behavior across GNOME Wayland setups.
                window_decorations: Some(gpui::WindowDecorations::Client),
                app_id: Some("rusty-autoclicker".to_string()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(AutoClickApp::new);
                let focus_handle = view.read(cx).focus_handle(cx);
                window.focus(&focus_handle, cx);
                // Poll status while the app is open so the UI reflects background worker state.
                cx.spawn({
                    let view = view.downgrade();
                    async move |cx| {
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(200))
                                .await;
                            let ok = view.update(cx, |app, cx| {
                                app.tick(cx);
                            });
                            if ok.is_err() {
                                break;
                            }
                        }
                    }
                })
                .detach();

                // Local control socket (Wayland-friendly global-shortcut hook):
                // users can bind a GNOME shortcut to `autoclick --toggle-pause` / `--stop`.
                match control::start_listener() {
                    Ok(rx) => {
                        cx.spawn({
                            let view = view.downgrade();
                            async move |cx| {
                                loop {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(100))
                                        .await;
                                    while let Ok(cmd) = rx.try_recv() {
                                        let ok = view.update(cx, |app, cx| {
                                            app.handle_control_command(cmd, cx);
                                        });
                                        if ok.is_err() {
                                            return;
                                        }
                                    }
                                }
                            }
                        })
                        .detach();
                    }
                    Err(e) => {
                        eprintln!("{e}");
                    }
                }

                view
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
