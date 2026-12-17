use crate::autoclick::{AutoClicker, RunState, RuntimeStatus};
use crate::config::{AppConfig, MouseButton};
use crate::input::mouse::ScreenSize;
use gpui::{
    App, Context, FocusHandle, Focusable, KeyDownEvent, MouseButton as GpuiMouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, rgba,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    TargetX,
    TargetY,
    IntervalMinutes,
    IntervalSeconds,
    ClickCount,
    RandomMin,
    RandomMax,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::TargetX => "X",
            Field::TargetY => "Y",
            Field::IntervalMinutes => "Minutes",
            Field::IntervalSeconds => "Seconds",
            Field::ClickCount => "Clicks",
            Field::RandomMin => "Random min (s)",
            Field::RandomMax => "Random max (s)",
        }
    }
}

pub struct AutoClickApp {
    config: AppConfig,
    status: RuntimeStatus,
    clicker: AutoClicker,
    focus_handle: FocusHandle,
    active_field: Option<Field>,
    draft: String,
    message: String,
    screen: ScreenSize,
}

impl AutoClickApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load();
        let mut app = Self {
            config,
            status: RuntimeStatus::default(),
            clicker: AutoClicker::default(),
            focus_handle: cx.focus_handle(),
            active_field: None,
            draft: String::new(),
            message: "Ready. Tip: set coordinates manually or use Pick.".to_string(),
            screen: ScreenSize::default(),
        };
        app.refresh_screen_from_primary(cx);
        app
    }

    fn refresh_screen_from_primary(&mut self, cx: &mut App) {
        if let Some(display) = cx.primary_display() {
            let bounds = display.bounds();
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            self.screen = ScreenSize {
                width: (w as i32).max(1),
                height: (h as i32).max(1),
            };
        }
    }

    fn sync_status(&mut self) {
        self.status = self.clicker.status();
    }

    fn value_for(&self, field: Field) -> String {
        if self.active_field == Some(field) {
            return self.draft.clone();
        }
        match field {
            Field::TargetX => self.config.target_x.to_string(),
            Field::TargetY => self.config.target_y.to_string(),
            Field::IntervalMinutes => self.config.interval_minutes.to_string(),
            Field::IntervalSeconds => self.config.interval_seconds.to_string(),
            Field::ClickCount => self.config.click_count.to_string(),
            Field::RandomMin => self.config.random_min_seconds.to_string(),
            Field::RandomMax => self.config.random_max_seconds.to_string(),
        }
    }

    fn select_field(&mut self, field: Field, cx: &mut Context<Self>) {
        self.commit_active_field();
        self.active_field = Some(field);
        self.draft = self.value_for(field);
        if self.draft == "0" && matches!(field, Field::ClickCount) {
            // keep as-is
        }
        cx.notify();
    }

    fn commit_active_field(&mut self) {
        let Some(field) = self.active_field else {
            return;
        };
        let trimmed = self.draft.trim();
        if trimmed.is_empty() {
            self.active_field = None;
            return;
        }
        if let Ok(v) = trimmed.parse::<i64>() {
            let v = v.max(0);
            match field {
                Field::TargetX => self.config.target_x = v as i32,
                Field::TargetY => self.config.target_y = v as i32,
                Field::IntervalMinutes => self.config.interval_minutes = v as u64,
                Field::IntervalSeconds => self.config.interval_seconds = (v as u64).min(59),
                Field::ClickCount => self.config.click_count = v as u32,
                Field::RandomMin => self.config.random_min_seconds = v as u64,
                Field::RandomMax => self.config.random_max_seconds = v as u64,
            }
        }
        self.active_field = None;
    }

    fn adjust_field(&mut self, field: Field, delta: i64, cx: &mut Context<Self>) {
        self.commit_active_field();
        let cur = match field {
            Field::TargetX => self.config.target_x as i64,
            Field::TargetY => self.config.target_y as i64,
            Field::IntervalMinutes => self.config.interval_minutes as i64,
            Field::IntervalSeconds => self.config.interval_seconds as i64,
            Field::ClickCount => self.config.click_count as i64,
            Field::RandomMin => self.config.random_min_seconds as i64,
            Field::RandomMax => self.config.random_max_seconds as i64,
        };
        let mut next = (cur + delta).max(0);
        if field == Field::IntervalSeconds {
            next = next.min(59);
        }
        match field {
            Field::TargetX => self.config.target_x = next as i32,
            Field::TargetY => self.config.target_y = next as i32,
            Field::IntervalMinutes => self.config.interval_minutes = next as u64,
            Field::IntervalSeconds => self.config.interval_seconds = next as u64,
            Field::ClickCount => self.config.click_count = next as u32,
            Field::RandomMin => self.config.random_min_seconds = next as u64,
            Field::RandomMax => self.config.random_max_seconds = next as u64,
        }
        cx.notify();
    }

    fn start(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.commit_active_field();
        self.refresh_screen_from_primary(cx);
        let mut config = self.config.clone();
        if !config.infinite && config.click_count == 0 {
            config.infinite = true;
        }
        // basic validation
        if !config.randomize && config.interval_total_seconds() == 0 {
            self.message = "Interval must be at least 1 second.".to_string();
            cx.notify();
            return;
        }
        if config.randomize && config.random_min_seconds == 0 && config.random_max_seconds == 0 {
            self.message = "Random interval must be at least 1 second.".to_string();
            cx.notify();
            return;
        }
        match self.clicker.start(config, self.screen) {
            Ok(()) => {
                self.message = "Autoclicker started.".to_string();
            }
            Err(e) => {
                self.message = e;
            }
        }
        self.sync_status();
        cx.notify();
    }

    fn pause_or_resume(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.sync_status();
        match self.status.state {
            RunState::Running => {
                self.clicker.pause();
                self.message = "Paused.".to_string();
            }
            RunState::Paused => {
                self.clicker.resume();
                self.message = "Resumed.".to_string();
            }
            _ => {}
        }
        self.sync_status();
        cx.notify();
    }

    fn stop(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.clicker.stop();
        self.sync_status();
        self.message = "Stopped.".to_string();
        cx.notify();
    }

    fn test_click(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_active_field();
        self.refresh_screen_from_primary(cx);
        match self.clicker.test_click(&self.config, self.screen) {
            Ok(()) => {
                self.message = format!(
                    "Test click sent to ({}, {}).",
                    self.config.target_x, self.config.target_y
                )
            }
            Err(e) => self.message = e,
        }
        cx.notify();
    }

    fn save_config(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_active_field();
        match self.config.save() {
            Ok(()) => self.message = "Config saved.".to_string(),
            Err(e) => self.message = e,
        }
        cx.notify();
    }

    fn toggle_infinite(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.config.infinite = !self.config.infinite;
        cx.notify();
    }

    fn toggle_random(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.config.randomize = !self.config.randomize;
        cx.notify();
    }

    fn set_button(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        self.config.button = button;
        cx.notify();
    }

    pub fn tick(&mut self, cx: &mut Context<Self>) {
        let before = self.status.clone();
        self.sync_status();
        if before.state != self.status.state
            || before.clicks_done != self.status.clicks_done
            || before.next_click_in_secs != self.status.next_click_in_secs
            || before.last_message != self.status.last_message
        {
            if self.message.is_empty()
                || self.message == before.last_message
                || matches!(
                    before.state,
                    RunState::Running | RunState::Paused | RunState::Stopping
                )
            {
                self.message = self.status.last_message.clone();
            }
            cx.notify();
        }
    }

    fn open_picker(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.commit_active_field();
        self.refresh_screen_from_primary(cx);
        let Some(display) = cx.primary_display() else {
            self.message = "No primary display found.".to_string();
            cx.notify();
            return;
        };
        let display_id = display.id();
        let bounds = display.bounds();
        let app_entity = cx.entity().downgrade();

        let options = WindowOptions {
            // Fullscreen gives us a surface that covers the display, so click coordinates
            // map to display-local coordinates. This is the most reliable v1 picker on Wayland.
            window_bounds: Some(WindowBounds::Fullscreen(bounds)),
            display_id: Some(display_id),
            titlebar: None,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            focus: true,
            show: true,
            kind: gpui::WindowKind::Normal,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };

        cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| PickerOverlay {
                display_origin: bounds.origin,
                app: app_entity.clone(),
                focus_handle: cx.focus_handle(),
            });
            let fh = view.read(cx).focus_handle.clone();
            window.focus(&fh, cx);
            view
        })
        .detach_and_log_err(cx);

        self.message =
            "Pick mode: click anywhere on the overlay to set target. Press Esc to cancel."
                .to_string();
        cx.notify();
    }
}

impl Focusable for AutoClickApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AutoClickApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_status();

        let status_color = match &self.status.state {
            RunState::Idle => rgb(0x8a8f98),
            RunState::Running => rgb(0x34c759),
            RunState::Paused => rgb(0xf5a623),
            RunState::Stopping => rgb(0xf5a623),
            RunState::Error(_) => rgb(0xff5f57),
        };

        let status_label = match &self.status.state {
            RunState::Idle => "Idle",
            RunState::Running => "Running",
            RunState::Paused => "Paused",
            RunState::Stopping => "Stopping",
            RunState::Error(_) => "Error",
        };

        let total_label = if self.status.clicks_total == 0 {
            "∞".to_string()
        } else {
            self.status.clicks_total.to_string()
        };

        let next_label = self
            .status
            .next_click_in_secs
            .map(|s| format!("{s}s"))
            .unwrap_or_else(|| "—".to_string());

        let can_start = matches!(self.status.state, RunState::Idle | RunState::Error(_));
        let can_pause_resume = matches!(self.status.state, RunState::Running | RunState::Paused);
        let can_stop = matches!(
            self.status.state,
            RunState::Running | RunState::Paused | RunState::Stopping
        );

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .size_full()
            .bg(rgb(0x111315))
            .text_color(rgb(0xf2f3f5))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div().flex().flex_col().gap(px(2.)).child(
                            div().text_size(px(24.)).font_weight(gpui::FontWeight::BOLD).child("AutoClick")
                        ).child(
                            div().text_size(px(12.)).text_color(rgb(0x9aa0a6)).child("Rust + GPUI + /dev/uinput")
                        )
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(status_color))
                            .child(div().text_size(px(13.)).text_color(status_color).child(status_label.to_string()))
                    )
            )
            .child(section(
                "Target",
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.))
                    .child(number_field(self, Field::TargetX, cx))
                    .child(number_field(self, Field::TargetY, cx))
                    .child(action_button("Pick", rgb(0x2a2f36), rgb(0xe6e7ea), cx.listener(|this, _, window, cx| this.open_picker(window, cx))))
                    .child(action_button("Test click", rgb(0x2a2f36), rgb(0xe6e7ea), cx.listener(|this, _, window, cx| this.test_click(window, cx))))
            ))
            .child(section(
                "Timing",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div().flex().items_end().gap(px(10.))
                            .child(number_field(self, Field::IntervalMinutes, cx))
                            .child(number_field(self, Field::IntervalSeconds, cx))
                            .child(toggle_chip("Randomize", self.config.randomize, cx.listener(|this, _, window, cx| this.toggle_random(window, cx))))
                    )
                    .when(self.config.randomize, |d| {
                        d.child(
                            div().flex().items_end().gap(px(10.))
                                .child(number_field(self, Field::RandomMin, cx))
                                .child(number_field(self, Field::RandomMax, cx))
                                .child(div().text_size(px(11.)).text_color(rgb(0x9aa0a6)).pb(px(8.)).child("Uses random seconds between min/max."))
                        )
                    })
            ))
            .child(section(
                "Clicks",
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.))
                    .child(number_field(self, Field::ClickCount, cx))
                    .child(toggle_chip("Infinite", self.config.infinite, cx.listener(|this, _, window, cx| this.toggle_infinite(window, cx))))
                    .child(div().flex().gap(px(6.)).pb(px(2.))
                        .child(button_choice("Left", self.config.button == MouseButton::Left, cx.listener(|this, _, _, cx| this.set_button(MouseButton::Left, cx))))
                        .child(button_choice("Right", self.config.button == MouseButton::Right, cx.listener(|this, _, _, cx| this.set_button(MouseButton::Right, cx))))
                        .child(button_choice("Middle", self.config.button == MouseButton::Middle, cx.listener(|this, _, _, cx| this.set_button(MouseButton::Middle, cx))))
                    )
            ))
            .child(
                div().flex().gap(px(10.)).mt(px(4.))
                    .child(action_button_primary("Start", can_start, cx.listener(|this, _, window, cx| this.start(window, cx))))
                    .child(action_button("Pause / Resume", if can_pause_resume { rgb(0x2a2f36) } else { rgb(0x1d2024) }, if can_pause_resume { rgb(0xf2f3f5) } else { rgb(0x666b73) }, cx.listener(move |this, _, window, cx| if can_pause_resume { this.pause_or_resume(window, cx) })))
                    .child(action_button("Stop", if can_stop { rgb(0x3a1f1f) } else { rgb(0x1d2024) }, if can_stop { rgb(0xffb4ae) } else { rgb(0x666b73) }, cx.listener(move |this, _, window, cx| if can_stop { this.stop(window, cx) })))
                    .child(action_button("Save config", rgb(0x2a2f36), rgb(0xe6e7ea), cx.listener(|this, _, window, cx| this.save_config(window, cx))))
            )
            .child(section(
                "Status",
                div().flex().flex_col().gap(px(6.))
                    .child(stat_row("Progress", format!("{} / {}", self.status.clicks_done, total_label)))
                    .child(stat_row("Next click", next_label))
                    .child(stat_row("Screen", format!("{} x {}", self.screen.width, self.screen.height)))
                    .child(stat_row("Message", if !self.message.is_empty() { self.message.clone() } else { self.status.last_message.clone() }))
                    .child(div().text_size(px(11.)).text_color(rgb(0x8a8f98)).mt(px(4.)).child(
                        "Note: on GNOME Wayland global pointer control is restricted. This app uses a virtual uinput pointer device. Coordinate mapping may depend on session/display setup."
                    ))
            ))
    }
}

impl AutoClickApp {
    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.active_field else {
            return;
        };
        let ks = &event.keystroke;
        if ks.key == "enter" {
            self.commit_active_field();
            cx.notify();
            return;
        }
        if ks.key == "escape" {
            self.active_field = None;
            self.draft.clear();
            cx.notify();
            return;
        }
        if ks.key == "backspace" {
            self.draft.pop();
            cx.notify();
            return;
        }
        if let Some(ch) = ks.key_char.as_ref() {
            for c in ch.chars() {
                if c.is_ascii_digit()
                    || (c == '-'
                        && self.draft.is_empty()
                        && matches!(field, Field::TargetX | Field::TargetY))
                {
                    self.draft.push(c);
                }
            }
            cx.notify();
        } else if ks.key.len() == 1 {
            let c = ks.key.chars().next().unwrap();
            if c.is_ascii_digit()
                || (c == '-'
                    && self.draft.is_empty()
                    && matches!(field, Field::TargetX | Field::TargetY))
            {
                self.draft.push(c);
                cx.notify();
            }
        }
    }
}

fn section(title: impl Into<String>, content: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(rgb(0x191c20))
        .border_1()
        .border_color(rgb(0x2a2f36))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(0xa7adb4))
                .child(title.into()),
        )
        .child(content)
}

fn stat_row(label: &str, value: String) -> impl IntoElement {
    div()
        .flex()
        .gap(px(10.))
        .child(
            div()
                .w(px(90.))
                .text_size(px(12.))
                .text_color(rgb(0x9aa0a6))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(0xf2f3f5))
                .child(value),
        )
}

fn number_field(
    app: &AutoClickApp,
    field: Field,
    cx: &mut Context<AutoClickApp>,
) -> impl IntoElement {
    let active = app.active_field == Some(field);
    let value = app.value_for(field);
    let label = field.label().to_string();
    let border = if active { rgb(0x4a90e2) } else { rgb(0x3a4048) };
    let bg = if active { rgb(0x202833) } else { rgb(0x14171a) };

    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(0x9aa0a6))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .id(SharedString::from(format!("field-{:?}", field as u8)))
                        .w(px(96.))
                        .h(px(32.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .cursor_text()
                        .on_mouse_down(
                            GpuiMouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.select_field(field, cx);
                            }),
                        )
                        .child(div().text_size(px(13.)).child(if value.is_empty() {
                            "0".to_string()
                        } else {
                            value
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(small_step_button(
                            "+",
                            cx.listener(move |this, _, _, cx| this.adjust_field(field, 1, cx)),
                        ))
                        .child(small_step_button(
                            "-",
                            cx.listener(move |this, _, _, cx| this.adjust_field(field, -1, cx)),
                        )),
                ),
        )
}

fn small_step_button(
    label: &str,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .w(px(22.))
        .h(px(15.))
        .rounded(px(4.))
        .bg(rgb(0x2a2f36))
        .border_1()
        .border_color(rgb(0x3a4048))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .cursor_pointer()
        .on_mouse_down(GpuiMouseButton::Left, on_click)
        .child(label.to_string())
}

fn action_button(
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(bg)
        .border_1()
        .border_color(rgb(0x3a4048))
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .on_mouse_down(GpuiMouseButton::Left, on_click)
        .child(label.to_string())
}

fn action_button_primary(
    label: &str,
    enabled: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if enabled {
        rgb(0x2f7d4f)
    } else {
        rgb(0x1d2024)
    };
    let fg = if enabled {
        rgb(0xf2fff7)
    } else {
        rgb(0x666b73)
    };
    let border = if enabled {
        rgb(0x3f9b62)
    } else {
        rgb(0x2a2f36)
    };
    div()
        .px(px(14.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .when(enabled, |d| {
            d.on_mouse_down(GpuiMouseButton::Left, on_click)
        })
        .child(label.to_string())
}

fn toggle_chip(
    label: &str,
    on: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if on { rgb(0x26466d) } else { rgb(0x1a1d21) };
    let border = if on { rgb(0x4a90e2) } else { rgb(0x3a4048) };
    let fg = if on { rgb(0xdcebff) } else { rgb(0xa7adb4) };
    div()
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .on_mouse_down(GpuiMouseButton::Left, on_click)
        .child(format!("{}: {}", label, if on { "On" } else { "Off" }))
}

fn button_choice(
    label: &str,
    selected: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if selected {
        rgb(0x3a2e14)
    } else {
        rgb(0x1a1d21)
    };
    let border = if selected {
        rgb(0xf5a623)
    } else {
        rgb(0x3a4048)
    };
    let fg = if selected {
        rgb(0xffe7bf)
    } else {
        rgb(0xa7adb4)
    };
    div()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(7.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .on_mouse_down(GpuiMouseButton::Left, on_click)
        .child(label.to_string())
}

struct PickerOverlay {
    display_origin: Point<Pixels>,
    app: gpui::WeakEntity<AutoClickApp>,
    focus_handle: FocusHandle,
}

impl Focusable for PickerOverlay {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PickerOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let origin = self.display_origin;
        let app = self.app.clone();

        div()
            .id("picker-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(rgba(0x101318aa))
            .border_2()
            .border_color(rgb(0x4a90e2))
            .cursor_crosshair()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(24.))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            }))
            .on_mouse_down(
                GpuiMouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    // Mouse position is window-local. Add display origin to get global coordinates.
                    let x = (f32::from(origin.x) + f32::from(event.position.x)).round() as i32;
                    let y = (f32::from(origin.y) + f32::from(event.position.y)).round() as i32;
                    let _ = app.update(cx, |app, cx| {
                        app.config.target_x = x;
                        app.config.target_y = y;
                        app.message = format!(
                            "Target set to ({}, {}).",
                            app.config.target_x, app.config.target_y
                        );
                        cx.notify();
                    });
                    window.remove_window();
                },
            )
            .child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(8.))
                    .bg(rgb(0x1a1d21))
                    .border_1()
                    .border_color(rgb(0x4a90e2))
                    .text_color(rgb(0xf2f3f5))
                    .text_size(px(13.))
                    .child("Click anywhere to set target coordinates. Press Esc to cancel."),
            )
    }
}
