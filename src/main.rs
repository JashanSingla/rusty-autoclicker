mod autoclick;
mod config;
mod input;
mod ui;

use gpui::Focusable;
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use ui::AutoClickApp;

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(760.), px(640.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("AutoClick".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| AutoClickApp::new(cx));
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
                view
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
