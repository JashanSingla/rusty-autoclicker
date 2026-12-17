use crate::autoclick::{AutoClicker, RunState, RuntimeStatus};
use crate::config::{AppConfig, MouseButton};
use crate::control::ControlCommand;
use crate::input::mouse::ScreenLayout;
use gpui::{
    App, BoxShadow, Context, Decorations, FocusHandle, Focusable, KeyDownEvent,
    MouseButton as GpuiMouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, SharedString,
    Window, WindowBounds, WindowOptions, div, linear_color_stop, linear_gradient, point,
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
    layout: ScreenLayout,
    last_seen_clicks: u32,
    flash_until: Option<std::time::Instant>,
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
            layout: ScreenLayout::default(),
            last_seen_clicks: 0,
            flash_until: None,
        };
        app.refresh_layout(cx);
        app
    }

    fn refresh_layout(&mut self, cx: &mut App) {
        let displays = cx.displays();
        if displays.is_empty() {
            return;
        }

        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;

        for d in &displays {
            let b = d.bounds();
            let ox = f32::from(b.origin.x).round() as i32;
            let oy = f32::from(b.origin.y).round() as i32;
            let w = f32::from(b.size.width).round() as i32;
            let h = f32::from(b.size.height).round() as i32;
            min_x = min_x.min(ox);
            min_y = min_y.min(oy);
            max_x = max_x.max(ox + w);
            max_y = max_y.max(oy + h);
        }

        // Fallback to primary display if anything looks odd.
        if min_x == i32::MAX || min_y == i32::MAX || max_x <= min_x || max_y <= min_y {
            if let Some(display) = cx.primary_display() {
                let b = display.bounds();
                let ox = f32::from(b.origin.x).round() as i32;
                let oy = f32::from(b.origin.y).round() as i32;
                let w = f32::from(b.size.width).round() as i32;
                let h = f32::from(b.size.height).round() as i32;
                self.layout = ScreenLayout {
                    origin_x: ox,
                    origin_y: oy,
                    width: w.max(1),
                    height: h.max(1),
                };
                return;
            }
        }

        self.layout = ScreenLayout {
            origin_x: min_x,
            origin_y: min_y,
            width: (max_x - min_x).max(1),
            height: (max_y - min_y).max(1),
        };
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
        self.refresh_layout(cx);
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
        match self.clicker.start(config, self.layout) {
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
        self.refresh_layout(cx);
        match self.clicker.test_click(&self.config, self.layout) {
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

        let mut should_notify = false;

        if self.status.clicks_done > self.last_seen_clicks {
            self.last_seen_clicks = self.status.clicks_done;
            if self.config.visual_flash {
                self.flash_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(180));
                should_notify = true;
            }
            if self.config.click_sound {
                print!("\x07");
                use std::io::Write;
                let _ = std::io::stdout().flush();
            }
        }

        if let Some(until) = self.flash_until {
            if std::time::Instant::now() >= until {
                self.flash_until = None;
                should_notify = true;
            } else {
                should_notify = true;
            }
        }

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
            should_notify = true;
        }

        if should_notify {
            cx.notify();
        }
    }

    pub fn handle_control_command(&mut self, cmd: ControlCommand, cx: &mut Context<Self>) {
        match cmd {
            ControlCommand::TogglePause => {
                self.sync_status();
                match self.status.state {
                    RunState::Running => {
                        self.clicker.pause();
                        self.message = "Paused (global shortcut).".to_string();
                    }
                    RunState::Paused => {
                        self.clicker.resume();
                        self.message = "Resumed (global shortcut).".to_string();
                    }
                    _ => {
                        self.message = "Toggle-pause ignored (not running).".to_string();
                    }
                }
            }
            ControlCommand::Stop => {
                self.clicker.stop();
                self.message = "Stopped (global shortcut).".to_string();
            }
            ControlCommand::Start => {
                self.sync_status();
                if matches!(self.status.state, RunState::Running | RunState::Paused) {
                    self.message = "Start ignored (already running).".to_string();
                } else {
                    self.refresh_layout(cx);
                    let mut config = self.config.clone();
                    if !config.infinite && config.click_count == 0 {
                        config.infinite = true;
                    }
                    match self.clicker.start(config, self.layout) {
                        Ok(()) => self.message = "Started (global shortcut).".to_string(),
                        Err(e) => self.message = e,
                    }
                }
            }
        }
        self.sync_status();
        cx.notify();
    }

    fn open_picker(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.commit_active_field();
        self.refresh_layout(cx);
        let Some(display) = cx.primary_display() else {
            self.message = "No primary display found.".to_string();
            cx.notify();
            return;
        };
        let display_id = display.id();
        let bounds = display.bounds();
        let app_entity = cx.entity().downgrade();
        let start_x = self.config.target_x;
        let start_y = self.config.target_y;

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
            window_decorations: Some(gpui::WindowDecorations::Client),
            ..Default::default()
        };

        cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| {
                PickerOverlay::new(cx, bounds.origin, start_x, start_y, app_entity.clone())
            });
            let fh = view.read(cx).focus_handle.clone();
            window.focus(&fh, cx);
            view
        })
        .detach_and_log_err(cx);

        self.message =
            "Pick mode: drag the assistive ball; coordinates update live. Release to place target, Enter/Confirm to lock."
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_status();

        let status_color = match &self.status.state {
            RunState::Idle => rgb(0x9a9da3),
            RunState::Running => rgb(0xd7dbe0),
            RunState::Paused => rgb(0xc8ccd2),
            RunState::Stopping => rgb(0xc8ccd2),
            RunState::Error(_) => rgb(0xf0b2aa),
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

        let flash = self
            .flash_until
            .map(|t| t > std::time::Instant::now())
            .unwrap_or(false);

        let is_client = matches!(window.window_decorations(), Decorations::Client { .. });
        let titlebar = if is_client {
            Some(
                div()
                    .id("window-titlebar")
                    .h(px(40.))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.))
                    .rounded(px(14.))
                    .bg(rgba(0xffffff0f))
                    .border_1()
                    .border_color(rgba(0xffffff20))
                    .on_mouse_down(GpuiMouseButton::Left, |_, window, _| {
                        window.start_window_move()
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(rgba(0xffffff55)))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(0xd3d7dd))
                                    .child("Rusty Autoclicker"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(window_control_button(
                                "—",
                                rgba(0xffffff10),
                                rgb(0xe6e8ec),
                                |window| window.minimize_window(),
                            ))
                            .child(window_control_button(
                                "□",
                                rgba(0xffffff10),
                                rgb(0xe6e8ec),
                                |window| window.zoom_window(),
                            ))
                            .child(window_control_button(
                                "×",
                                rgba(0xd96b5f33),
                                rgb(0xffd7d2),
                                |window| window.remove_window(),
                            )),
                    ),
            )
        } else {
            None
        };

        let content = div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
            }))
            .size_full()
            .relative()
            .bg(rgb(0x0a0b0d))
            .text_color(rgb(0xf3f4f6))
            .overflow_hidden()
            .child(background_layer())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(rgba(0xffffff10), 0.),
                        linear_color_stop(rgba(0x00000000), 1.),
                    ))
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .p(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .when(flash, |d| d.bg(rgba(0xffffff08)))
                    .children(titlebar)
                    .child(
                glass_panel(GlassLevel::Hero)
                    .p(px(18.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div().flex().flex_col().gap(px(4.))
                            .child(div().text_size(px(11.)).text_color(rgb(0xa8adb5)).child("RUSTY AUTOCLICKER"))
                            .child(
                                div().text_size(px(30.)).font_weight(gpui::FontWeight::BOLD).child("Liquid control, precise clicks.")
                            )
                            .child(
                                div().text_size(px(13.)).text_color(rgb(0xb6bbc3)).child("Native Rust + GPUI + direct uinput. No external clicker daemon.")
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(14.))
                            .py(px(10.))
                            .rounded(px(999.))
                            .bg(rgba(0xffffff10))
                            .border_1()
                            .border_color(rgba(0xffffff28))
                            .child(div().size(px(8.)).rounded_full().bg(status_color).shadow(small_glow()))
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
            .child(section(
                "Feedback & shortcuts",
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div().flex().items_center().gap(px(10.))
                            .child(toggle_chip("Visual flash", self.config.visual_flash, cx.listener(|this, _, _window, cx| { this.config.visual_flash = !this.config.visual_flash; cx.notify(); })))
                            .child(toggle_chip("Click sound", self.config.click_sound, cx.listener(|this, _, _window, cx| { this.config.click_sound = !this.config.click_sound; cx.notify(); })))
                            .child(div().text_size(px(11.)).text_color(rgb(0xaeb3bb)).child("Disabled by default. Sound uses terminal bell."))
                    )
                    .child(
                        div().text_size(px(11.)).text_color(rgb(0xaeb3bb)).child(
                            "Wayland global shortcut (GNOME): bind a custom shortcut to `autoclick --toggle-pause` and another to `autoclick --stop`."
                        )
                    )
            ))
            .child(
                glass_panel(GlassLevel::Card)
                    .p(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(action_button_primary("Start", can_start, cx.listener(|this, _, window, cx| this.start(window, cx))))
                    .child(action_button("Pause / Resume", if can_pause_resume { rgba(0xffffff18) } else { rgba(0xffffff0a) }, if can_pause_resume { rgb(0xf3f4f6) } else { rgb(0x7f858d) }, cx.listener(move |this, _, window, cx| if can_pause_resume { this.pause_or_resume(window, cx) })))
                    .child(action_button("Stop", if can_stop { rgba(0xffb4ae18) } else { rgba(0xffffff0a) }, if can_stop { rgb(0xffd7d2) } else { rgb(0x7f858d) }, cx.listener(move |this, _, window, cx| if can_stop { this.stop(window, cx) })))
                    .child(action_button("Save config", rgba(0xffffff12), rgb(0xe7eaee), cx.listener(|this, _, window, cx| this.save_config(window, cx))))
                    .child(div().flex_1())
                    .child(div().text_size(px(11.)).text_color(rgb(0xa8adb5)).child("Global stop shortcut: `autoclick --stop`"))
            )
            .child(section(
                "Status",
                div().flex().flex_col().gap(px(6.))
                    .child(stat_row("Progress", format!("{} / {}", self.status.clicks_done, total_label)))
                    .child(stat_row("Next click", next_label))
                    .child(stat_row("Layout", format!("{}x{} @ ({},{})", self.layout.width, self.layout.height, self.layout.origin_x, self.layout.origin_y)))
                    .child(stat_row("Message", if !self.message.is_empty() { self.message.clone() } else { self.status.last_message.clone() }))
                    .child(div().text_size(px(11.)).text_color(rgb(0xa8adb5)).mt(px(4.)).child(
                        "Wayland note: this uses a virtual uinput absolute pointer. Coordinates are mapped to desktop layout bounds reported by GPUI (origin + size). On fractional scaling/multi-monitor setups, use Pick/Test and adjust if needed."
                    ))
            ))
            );

        // Add a resize affordance for client-side decorations / fallback.
        content.child(
            div()
                .absolute()
                .right(px(2.))
                .bottom(px(2.))
                .size(px(18.))
                .cursor_pointer()
                .on_mouse_down(GpuiMouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(gpui::ResizeEdge::BottomRight);
                })
                .child(
                    div()
                        .size_full()
                        .text_size(px(10.))
                        .text_color(rgba(0xffffff55))
                        .child("◢"),
                ),
        )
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

#[derive(Clone, Copy)]
enum GlassLevel {
    Hero,
    Card,
}

fn glass_panel(level: GlassLevel) -> gpui::Div {
    let (bg, border, shadow) = match level {
        GlassLevel::Hero => (
            rgba(0xffffff14),
            rgba(0xffffff30),
            panel_shadow(28., 0x00000088),
        ),
        GlassLevel::Card => (
            rgba(0xffffff0f),
            rgba(0xffffff24),
            panel_shadow(20., 0x00000066),
        ),
    };
    div()
        .rounded(px(18.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .shadow(shadow)
}

fn panel_shadow(blur: f32, color: u32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(10.)),
        blur_radius: px(blur),
        spread_radius: px(-6.),
        inset: false,
    }]
}

fn small_glow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0xffffff33).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(10.),
        spread_radius: px(-2.),
        inset: false,
    }]
}

fn background_layer() -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .left(px(-120.))
                .top(px(-80.))
                .w(px(520.))
                .h(px(320.))
                .rounded(px(260.))
                .bg(linear_gradient(
                    120.,
                    linear_color_stop(rgba(0xffffff18), 0.),
                    linear_color_stop(rgba(0xffffff00), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .right(px(-60.))
                .top(px(120.))
                .w(px(520.))
                .h(px(420.))
                .rounded(px(260.))
                .bg(linear_gradient(
                    210.,
                    linear_color_stop(rgba(0xcfd6df1f), 0.),
                    linear_color_stop(rgba(0x00000000), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(120.))
                .bottom(px(-120.))
                .w(px(620.))
                .h(px(320.))
                .rounded(px(300.))
                .bg(linear_gradient(
                    20.,
                    linear_color_stop(rgba(0xffffff12), 0.),
                    linear_color_stop(rgba(0x00000000), 1.),
                )),
        )
        .child(div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x121418cc), 0.),
            linear_color_stop(rgba(0x050607ee), 1.),
        )))
}

fn section(title: impl Into<String>, content: impl IntoElement) -> impl IntoElement {
    glass_panel(GlassLevel::Card)
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(0xb8bec7))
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
                .text_color(rgb(0xa8adb5))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(0xf3f4f6))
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
    let border = if active {
        rgba(0xffffff66)
    } else {
        rgba(0xffffff20)
    };
    let bg = if active {
        rgba(0xffffff1c)
    } else {
        rgba(0x00000038)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(0xa8adb5))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .id(SharedString::from(format!("field-{:?}", field as u8)))
                        .w(px(104.))
                        .h(px(36.))
                        .px(px(10.))
                        .rounded(px(10.))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .shadow(panel_shadow(10., 0x00000044))
                        .flex()
                        .items_center()
                        .cursor_text()
                        .hover(|s| s.bg(rgba(0xffffff20)).border_color(rgba(0xffffff40)))
                        .on_mouse_down(
                            GpuiMouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                window.focus(&this.focus_handle, cx);
                                this.select_field(field, cx);
                            }),
                        )
                        .child(div().text_size(px(13.)).text_color(rgb(0xf3f4f6)).child(
                            if value.is_empty() {
                                "0".to_string()
                            } else {
                                value
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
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
        .w(px(24.))
        .h(px(16.))
        .rounded(px(6.))
        .bg(rgba(0xffffff10))
        .border_1()
        .border_color(rgba(0xffffff22))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .text_color(rgb(0xd7dbe0))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff1e)).border_color(rgba(0xffffff40)))
        .on_mouse_down(GpuiMouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(label.to_string())
}

fn action_button(
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .px(px(14.))
        .py(px(9.))
        .rounded(px(12.))
        .bg(bg)
        .border_1()
        .border_color(rgba(0xffffff26))
        .shadow(panel_shadow(10., 0x00000055))
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff20)).border_color(rgba(0xffffff42)))
        .on_mouse_down(GpuiMouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(label.to_string())
}

fn window_control_button(
    label: &str,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    action: impl Fn(&mut Window) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("winctl-{label}")))
        .w(px(30.))
        .h(px(24.))
        .rounded(px(8.))
        .bg(bg)
        .border_1()
        .border_color(rgba(0xffffff22))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .text_color(fg)
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff24)).border_color(rgba(0xffffff44)))
        .on_mouse_down(GpuiMouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            action(window);
        })
        .child(label.to_string())
}

fn action_button_primary(
    label: &str,
    enabled: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if enabled {
        rgba(0xffffff2a)
    } else {
        rgba(0xffffff0a)
    };
    let fg = if enabled {
        rgb(0xf7f8fa)
    } else {
        rgb(0x7f858d)
    };
    let border = if enabled {
        rgba(0xffffff58)
    } else {
        rgba(0xffffff18)
    };
    div()
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .shadow(panel_shadow(16., 0x00000066))
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(enabled, |d| {
            d.hover(|s| s.bg(rgba(0xffffff38)).border_color(rgba(0xffffff78)))
                .on_mouse_down(GpuiMouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    on_click(event, window, cx);
                })
        })
        .child(label.to_string())
}

fn toggle_chip(
    label: &str,
    on: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if on {
        rgba(0xffffff24)
    } else {
        rgba(0x00000030)
    };
    let border = if on {
        rgba(0xffffff58)
    } else {
        rgba(0xffffff1e)
    };
    let fg = if on { rgb(0xf5f6f8) } else { rgb(0xaeb3bb) };
    div()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(999.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .shadow(panel_shadow(8., 0x00000044))
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff20)).border_color(rgba(0xffffff40)))
        .on_mouse_down(GpuiMouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(format!("{}: {}", label, if on { "On" } else { "Off" }))
}

fn button_choice(
    label: &str,
    selected: bool,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let bg = if selected {
        rgba(0xffffff24)
    } else {
        rgba(0x00000030)
    };
    let border = if selected {
        rgba(0xffffff58)
    } else {
        rgba(0xffffff1e)
    };
    let fg = if selected {
        rgb(0xf5f6f8)
    } else {
        rgb(0xaeb3bb)
    };
    div()
        .px(px(12.))
        .py(px(7.))
        .rounded(px(999.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff1d)).border_color(rgba(0xffffff3a)))
        .on_mouse_down(GpuiMouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(label.to_string())
}

struct PickerOverlay {
    display_origin: Point<Pixels>,
    app: gpui::WeakEntity<AutoClickApp>,
    focus_handle: FocusHandle,
    /// Live assistive-ball position (follows mouse).
    cursor_x: i32,
    cursor_y: i32,
    /// Fixed saved target marker position.
    target_x: i32,
    target_y: i32,
    has_placed: bool,
    dragging: bool,
}

impl PickerOverlay {
    fn new(
        cx: &mut Context<Self>,
        display_origin: Point<Pixels>,
        start_x: i32,
        start_y: i32,
        app: gpui::WeakEntity<AutoClickApp>,
    ) -> Self {
        Self {
            display_origin,
            app,
            focus_handle: cx.focus_handle(),
            cursor_x: start_x,
            cursor_y: start_y,
            target_x: start_x,
            target_y: start_y,
            has_placed: true,
            dragging: false,
        }
    }

    fn global_from_local(&self, pos: Point<Pixels>) -> (i32, i32) {
        let x = (f32::from(self.display_origin.x) + f32::from(pos.x)).round() as i32;
        let y = (f32::from(self.display_origin.y) + f32::from(pos.y)).round() as i32;
        (x, y)
    }

    fn sync_target_to_app(&mut self, cx: &mut Context<Self>, msg: String) {
        let x = self.target_x;
        let y = self.target_y;
        let _ = self.app.update(cx, |app, cx| {
            app.config.target_x = x;
            app.config.target_y = y;
            app.message = msg;
            cx.notify();
        });
    }

    fn place_target(&mut self, x: i32, y: i32, cx: &mut Context<Self>) {
        self.cursor_x = x;
        self.cursor_y = y;
        self.target_x = x;
        self.target_y = y;
        self.has_placed = true;
        self.sync_target_to_app(
            cx,
            format!("Target placed at ({x}, {y}). Press Confirm to use it."),
        );
        cx.notify();
    }

    fn confirm_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // If user never clicked to place, use current cursor position.
        if !self.has_placed {
            self.target_x = self.cursor_x;
            self.target_y = self.cursor_y;
        }
        let x = self.target_x;
        let y = self.target_y;
        self.sync_target_to_app(cx, format!("Target set to ({x}, {y}). Ready to start."));
        window.remove_window();
    }
}

impl Focusable for PickerOverlay {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PickerOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let origin = self.display_origin;
        let cursor_x_local = (self.cursor_x as f32 - f32::from(origin.x)).max(0.0);
        let cursor_y_local = (self.cursor_y as f32 - f32::from(origin.y)).max(0.0);
        let target_x_local = (self.target_x as f32 - f32::from(origin.x)).max(0.0);
        let target_y_local = (self.target_y as f32 - f32::from(origin.y)).max(0.0);
        let cursor_x = self.cursor_x;
        let cursor_y = self.cursor_y;
        let target_x = self.target_x;
        let target_y = self.target_y;
        let has_placed = self.has_placed;

        div()
            .id("picker-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(rgba(0x00000018))
            .cursor_crosshair()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => window.remove_window(),
                    "enter" => this.confirm_and_close(window, cx),
                    _ => {}
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                let (x, y) = this.global_from_local(event.position);
                this.cursor_x = x;
                this.cursor_y = y;
                if this.dragging {
                    this.target_x = x;
                    this.target_y = y;
                    this.has_placed = true;
                    this.sync_target_to_app(cx, format!("Target: ({x}, {y}) (dragging)"));
                } else {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                GpuiMouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    let (x, y) = this.global_from_local(event.position);
                    this.dragging = true;
                    this.place_target(x, y, cx);
                }),
            )
            .on_mouse_up(
                GpuiMouseButton::Left,
                cx.listener(|this, _, _window, cx| {
                    if this.dragging {
                        this.dragging = false;
                        let x = this.target_x;
                        let y = this.target_y;
                        this.sync_target_to_app(cx, format!("Target placed at ({x}, {y}). Press Confirm to use it."));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                GpuiMouseButton::Left,
                cx.listener(|this, _, _window, cx| {
                    if this.dragging {
                        this.dragging = false;
                        let x = this.target_x;
                        let y = this.target_y;
                        this.sync_target_to_app(cx, format!("Target placed at ({x}, {y}). Press Confirm to use it."));
                        cx.notify();
                    }
                }),
            )
            // Crosshair follows the assistive ball (live cursor)
            .child(
                div()
                    .absolute()
                    .left(px(cursor_x_local - 1.0))
                    .top(px(0.))
                    .w(px(2.))
                    .h(px(5000.))
                    .bg(rgba(0xffffff24)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(cursor_y_local - 1.0))
                    .w(px(6000.))
                    .h(px(2.))
                    .bg(rgba(0xffffff24)),
            )
            // Assistive ball (moves in real time with mouse)
            .child(
                div()
                    .absolute()
                    .left(px(cursor_x_local - 16.0))
                    .top(px(cursor_y_local - 16.0))
                    .size(px(32.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgba(0xffffffcc))
                    .bg(rgba(0xffffff12))
                    .shadow(small_glow()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(cursor_x_local - 3.0))
                    .top(px(cursor_y_local - 3.0))
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgba(0xffffffff)),
            )
            // Fixed saved target marker (only after placement)
            .when(has_placed, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(target_x_local - 14.0))
                        .top(px(target_y_local - 1.0))
                        .w(px(28.))
                        .h(px(2.))
                        .bg(rgba(0xffe08aff)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(target_x_local - 1.0))
                        .top(px(target_y_local - 14.0))
                        .w(px(2.))
                        .h(px(28.))
                        .bg(rgba(0xffe08aff)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(target_x_local - 10.0))
                        .top(px(target_y_local - 10.0))
                        .size(px(20.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgba(0xffe08aff))
                        .bg(rgba(0xffe08a22)),
                )
            })
            // Live coordinate label near assistive ball
            .child(
                div()
                    .absolute()
                    .left(px(cursor_x_local + 20.0))
                    .top(px(cursor_y_local + 20.0))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .bg(rgba(0x00000099))
                    .border_1()
                    .border_color(rgba(0xffffff33))
                    .text_color(rgb(0xf5f6f8))
                    .text_size(px(12.))
                    .child(format!("X: {}  Y: {}", cursor_x, cursor_y)),
            )
            // Instruction / confirm panel
            .child(
                div()
                    .absolute()
                    .top(px(24.))
                    .left(px(24.))
                    .max_w(px(420.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(14.))
                    .bg(rgba(0x15181ccc))
                    .border_1()
                    .border_color(rgba(0xffffff33))
                    .shadow(panel_shadow(18., 0x00000088))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(rgb(0xf3f4f6))
                            .child("Pick target location"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xb8bec7))
                            .child("Drag the assistive ball to the exact point (live coordinates). Release to place the saved target marker, then Confirm."),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xd7dbe0))
                            .child(format!("Live cursor: ({}, {})", cursor_x, cursor_y)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if has_placed { rgb(0xffe08a) } else { rgb(0xa8adb5) })
                            .child(if has_placed {
                                format!("Saved target: ({}, {})", target_x, target_y)
                            } else {
                                "Saved target: not placed yet (Confirm will use current cursor)".to_string()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .mt(px(2.))
                            .child(action_button_primary(
                                "Confirm location",
                                true,
                                cx.listener(|this, _, window, cx| {
                                    this.confirm_and_close(window, cx);
                                }),
                            ))
                            .child(action_button(
                                "Cancel",
                                rgba(0xffffff10),
                                rgb(0xe7eaee),
                                cx.listener(|_, _, window, _| {
                                    window.remove_window();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(0xa8adb5))
                            .child("Tip: drag to reposition. Enter confirms, Esc cancels. Use GNOME shortcut for emergency stop while running."),
                    ),
            )
    }
}
