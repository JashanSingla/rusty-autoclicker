use crate::config::AppConfig;
use crate::input::mouse::{ClickRequest, ScreenLayout};
use crate::input::uinput::UinputMouse;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub enum RunState {
    Idle,
    Running,
    Paused,
    Stopping,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct RuntimeStatus {
    pub state: RunState,
    pub clicks_done: u32,
    pub clicks_total: u32, // 0 means infinite
    pub next_click_in_secs: Option<u64>,
    pub last_message: String,
}

impl Default for RuntimeStatus {
    fn default() -> Self {
        Self {
            state: RunState::Idle,
            clicks_done: 0,
            clicks_total: 0,
            next_click_in_secs: None,
            last_message: "Ready.".to_string(),
        }
    }
}

#[derive(Debug)]
struct Control {
    stop: bool,
    pause: bool,
    wake: Condvar,
}

pub struct AutoClicker {
    control: Arc<Mutex<Control>>,
    stop_flag: Arc<AtomicBool>,
    status: Arc<Mutex<RuntimeStatus>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Default for AutoClicker {
    fn default() -> Self {
        Self {
            control: Arc::new(Mutex::new(Control {
                stop: false,
                pause: false,
                wake: Condvar::new(),
            })),
            stop_flag: Arc::new(AtomicBool::new(false)),
            status: Arc::new(Mutex::new(RuntimeStatus::default())),
            worker: None,
        }
    }
}

impl AutoClicker {
    pub fn status(&self) -> RuntimeStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn is_running(&self) -> bool {
        matches!(self.status().state, RunState::Running | RunState::Paused)
    }

    pub fn start(&mut self, config: AppConfig, layout: ScreenLayout) -> Result<(), String> {
        self.cleanup_worker();
        if self.is_running() {
            return Err("Autoclicker is already running.".to_string());
        }

        let total = if config.infinite {
            0
        } else {
            config.click_count.max(1)
        };
        let interval = config.interval_total_seconds().max(1);

        self.stop_flag.store(false, Ordering::Relaxed);
        {
            let mut ctl = self.control.lock().map_err(|_| "Control lock poisoned")?;
            ctl.stop = false;
            ctl.pause = false;
            ctl.wake.notify_all();
        }
        {
            let mut st = self.status.lock().map_err(|_| "Status lock poisoned")?;
            *st = RuntimeStatus {
                state: RunState::Running,
                clicks_done: 0,
                clicks_total: total,
                next_click_in_secs: Some(interval),
                last_message: "Running.".to_string(),
            };
        }

        let control = Arc::clone(&self.control);
        let status = Arc::clone(&self.status);
        let stop_flag = Arc::clone(&self.stop_flag);

        let handle = thread::Builder::new()
            .name("autoclick-worker".to_string())
            .spawn(move || worker_loop(config, layout, control, stop_flag, status))
            .map_err(|e| format!("Failed to spawn worker thread: {e}"))?;

        self.worker = Some(handle);
        Ok(())
    }

    pub fn pause(&self) {
        if let Ok(mut ctl) = self.control.lock() {
            ctl.pause = true;
            ctl.wake.notify_all();
        }
        if let Ok(mut st) = self.status.lock() {
            if st.state == RunState::Running {
                st.state = RunState::Paused;
                st.last_message = "Paused.".to_string();
            }
        }
    }

    pub fn resume(&self) {
        if let Ok(mut ctl) = self.control.lock() {
            ctl.pause = false;
            ctl.wake.notify_all();
        }
        if let Ok(mut st) = self.status.lock() {
            if st.state == RunState::Paused {
                st.state = RunState::Running;
                st.last_message = "Running.".to_string();
            }
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Ok(mut ctl) = self.control.lock() {
            ctl.stop = true;
            ctl.pause = false;
            ctl.wake.notify_all();
        }
        if let Ok(mut st) = self.status.lock() {
            if matches!(st.state, RunState::Running | RunState::Paused) {
                st.state = RunState::Stopping;
                st.last_message = "Stopping...".to_string();
            }
        }
        self.cleanup_worker();
        if let Ok(mut st) = self.status.lock() {
            if matches!(
                st.state,
                RunState::Stopping | RunState::Running | RunState::Paused
            ) {
                st.state = RunState::Idle;
                st.next_click_in_secs = None;
                st.last_message = "Stopped.".to_string();
            }
        }
        self.stop_flag.store(false, Ordering::Relaxed);
    }

    pub fn test_click(&self, config: &AppConfig, layout: ScreenLayout) -> Result<(), String> {
        let mut mouse = UinputMouse::new(layout.width, layout.height)?;
        mouse.click(&ClickRequest {
            x: config.target_x,
            y: config.target_y,
            button: config.button.clone(),
            layout,
        })?;
        Ok(())
    }

    fn cleanup_worker(&mut self) {
        if let Some(handle) = self.worker.take() {
            if handle.is_finished() {
                let _ = handle.join();
            } else {
                // If still running (shouldn't when called after stop sets flag), detach by forgetting?
                // Better to join; stop() sets flag and then joins.
                let _ = handle.join();
            }
        }
    }
}

impl Drop for AutoClicker {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Ok(mut ctl) = self.control.lock() {
            ctl.stop = true;
            ctl.pause = false;
            ctl.wake.notify_all();
        }
        self.cleanup_worker();
    }
}

fn worker_loop(
    config: AppConfig,
    layout: ScreenLayout,
    control: Arc<Mutex<Control>>,
    stop_flag: Arc<AtomicBool>,
    status: Arc<Mutex<RuntimeStatus>>,
) {
    let mut mouse = match UinputMouse::new(layout.width, layout.height) {
        Ok(m) => m,
        Err(e) => {
            if let Ok(mut st) = status.lock() {
                st.state = RunState::Error(e.clone());
                st.last_message = e;
                st.next_click_in_secs = None;
            }
            return;
        }
    };

    let total = if config.infinite {
        0
    } else {
        config.click_count.max(1)
    };
    let mut done: u32 = 0;
    let mut rng_state = simple_seed();

    // Safety countdown before first click.
    let mut remaining = Duration::from_secs(3);
    let mut last_tick = Instant::now();
    loop {
        if should_stop(&control, &stop_flag) {
            let _ = mouse.release_all();
            set_idle_stopped(&status, done, total);
            return;
        }

        if is_paused(&control) {
            if let Ok(mut st) = status.lock() {
                st.state = RunState::Paused;
                st.clicks_done = done;
                st.clicks_total = total;
                st.next_click_in_secs = Some(remaining.as_secs());
                st.last_message = "Paused before start.".to_string();
            }
            wait_for_resume_or_stop(&control, &stop_flag);
            if should_stop(&control, &stop_flag) {
                let _ = mouse.release_all();
                set_idle_stopped(&status, done, total);
                return;
            }
            last_tick = Instant::now();
            continue;
        }

        let now = Instant::now();
        let dt = now.saturating_duration_since(last_tick);
        last_tick = now;
        remaining = remaining.saturating_sub(dt);

        if let Ok(mut st) = status.lock() {
            st.state = RunState::Running;
            st.clicks_done = done;
            st.clicks_total = total;
            st.next_click_in_secs = Some(remaining.as_secs());
            st.last_message = format!("Starting in {}s...", remaining.as_secs().max(1));
        }

        if remaining.is_zero() {
            break;
        }

        if wait_for_control_change(&control, &stop_flag, Duration::from_millis(100)) {
            let _ = mouse.release_all();
            set_idle_stopped(&status, done, total);
            return;
        }
    }

    // Main loop: wait interval, then click.
    loop {
        if should_stop(&control, &stop_flag) {
            break;
        }

        let mut remaining =
            Duration::from_secs(next_interval_seconds(&config, &mut rng_state).max(1));
        let mut last_tick = Instant::now();

        // Countdown loop (pause-aware, interruptible).
        loop {
            if should_stop(&control, &stop_flag) {
                let _ = mouse.release_all();
                set_idle_stopped(&status, done, total);
                return;
            }

            if is_paused(&control) {
                if let Ok(mut st) = status.lock() {
                    st.state = RunState::Paused;
                    st.clicks_done = done;
                    st.clicks_total = total;
                    st.next_click_in_secs = Some(remaining.as_secs());
                    st.last_message = "Paused.".to_string();
                }
                wait_for_resume_or_stop(&control, &stop_flag);
                if should_stop(&control, &stop_flag) {
                    let _ = mouse.release_all();
                    set_idle_stopped(&status, done, total);
                    return;
                }
                // Resume with remaining countdown preserved (no immediate click).
                last_tick = Instant::now();
                continue;
            }

            let now = Instant::now();
            let dt = now.saturating_duration_since(last_tick);
            last_tick = now;
            remaining = remaining.saturating_sub(dt);

            if let Ok(mut st) = status.lock() {
                st.state = RunState::Running;
                st.clicks_done = done;
                st.clicks_total = total;
                st.next_click_in_secs = Some(remaining.as_secs());
                st.last_message = format!("Next click in {}s", remaining.as_secs());
            }

            if remaining.is_zero() {
                // Timer elapsed: click is due now. Only dispatch when not paused/stopped.
                if is_paused(&control) {
                    if let Ok(mut st) = status.lock() {
                        st.state = RunState::Paused;
                        st.clicks_done = done;
                        st.clicks_total = total;
                        st.next_click_in_secs = Some(0);
                        st.last_message = "Paused.".to_string();
                    }
                    wait_for_resume_or_stop(&control, &stop_flag);
                    if should_stop(&control, &stop_flag) {
                        let _ = mouse.release_all();
                        set_idle_stopped(&status, done, total);
                        return;
                    }
                    // On resume from a boundary pause, start a fresh interval (no accidental immediate click).
                    remaining =
                        Duration::from_secs(next_interval_seconds(&config, &mut rng_state).max(1));
                    last_tick = Instant::now();
                    continue;
                }
                break;
            }

            if wait_for_control_change(&control, &stop_flag, Duration::from_millis(100)) {
                let _ = mouse.release_all();
                set_idle_stopped(&status, done, total);
                return;
            }
        }

        if should_stop(&control, &stop_flag) {
            break;
        }
        if is_paused(&control) {
            // Defensive: pause won a race before dispatch. Restart interval on next loop.
            continue;
        }

        let req = ClickRequest {
            x: config.target_x,
            y: config.target_y,
            button: config.button.clone(),
            layout,
        };
        match mouse.click_interruptible(&req, Some(&stop_flag)) {
            Ok(()) => {
                done = done.saturating_add(1);
                if let Ok(mut st) = status.lock() {
                    st.clicks_done = done;
                    st.clicks_total = total;
                    st.last_message = format!("Clicked at ({}, {}).", req.x, req.y);
                }
            }
            Err(e) => {
                if e == "Stopped." || should_stop(&control, &stop_flag) {
                    let _ = mouse.release_all();
                    set_idle_stopped(&status, done, total);
                    return;
                }
                if let Ok(mut st) = status.lock() {
                    st.state = RunState::Error(e.clone());
                    st.last_message = e;
                    st.next_click_in_secs = None;
                    st.clicks_done = done;
                    st.clicks_total = total;
                }
                let _ = mouse.release_all();
                return;
            }
        }

        if total > 0 && done >= total {
            let _ = mouse.release_all();
            if let Ok(mut st) = status.lock() {
                st.state = RunState::Idle;
                st.clicks_done = done;
                st.clicks_total = total;
                st.next_click_in_secs = None;
                st.last_message = format!("Completed {done} clicks.");
            }
            return;
        }
    }

    let _ = mouse.release_all();
    set_idle_stopped(&status, done, total);
}

fn set_idle_stopped(status: &Arc<Mutex<RuntimeStatus>>, done: u32, total: u32) {
    if let Ok(mut st) = status.lock() {
        st.state = RunState::Idle;
        st.clicks_done = done;
        st.clicks_total = total;
        st.next_click_in_secs = None;
        st.last_message = "Stopped.".to_string();
    }
}

fn should_stop(control: &Arc<Mutex<Control>>, stop_flag: &Arc<AtomicBool>) -> bool {
    stop_flag.load(Ordering::Relaxed) || control.lock().map(|c| c.stop).unwrap_or(true)
}

fn is_paused(control: &Arc<Mutex<Control>>) -> bool {
    control.lock().map(|c| c.pause).unwrap_or(false)
}

fn wait_for_control_change(
    control: &Arc<Mutex<Control>>,
    stop_flag: &Arc<AtomicBool>,
    timeout: Duration,
) -> bool {
    let guard = match control.lock() {
        Ok(g) => g,
        Err(_) => return true,
    };
    if guard.stop || stop_flag.load(Ordering::Relaxed) {
        return true;
    }
    // Condvar is inside the mutex-protected struct; borrow it before wait to satisfy borrow rules.
    let wake: *const Condvar = &guard.wake as *const Condvar;
    // SAFETY: Condvar lives inside Arc<Mutex<Control>> and is not moved or dropped while we hold Arc.
    let wake = unsafe { &*wake };
    let result = wake.wait_timeout_while(guard, timeout, |c| {
        !c.stop && !c.pause && !stop_flag.load(Ordering::Relaxed)
    });
    match result {
        Ok((guard, _)) => guard.stop || stop_flag.load(Ordering::Relaxed),
        Err(poisoned) => {
            let (guard, _) = poisoned.into_inner();
            guard.stop || stop_flag.load(Ordering::Relaxed)
        }
    }
}

fn wait_for_resume_or_stop(control: &Arc<Mutex<Control>>, stop_flag: &Arc<AtomicBool>) {
    let mut guard = match control.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    while guard.pause && !guard.stop && !stop_flag.load(Ordering::Relaxed) {
        let wake: *const Condvar = &guard.wake as *const Condvar;
        // SAFETY: Condvar lives inside Arc<Mutex<Control>> and is not moved or dropped while we hold Arc.
        let wake = unsafe { &*wake };
        guard = match wake.wait(guard) {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
    }
}

fn next_interval_seconds(config: &AppConfig, rng_state: &mut u64) -> u64 {
    if config.randomize {
        let min = config
            .random_min_seconds
            .min(config.random_max_seconds)
            .max(1);
        let max = config
            .random_min_seconds
            .max(config.random_max_seconds)
            .max(min);
        let span = max - min + 1;
        min + (next_u64(rng_state) % span)
    } else {
        config.interval_total_seconds().max(1)
    }
}

fn simple_seed() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    now.as_nanos() as u64 ^ ((std::process::id() as u64) << 32)
}

fn next_u64(state: &mut u64) -> u64 {
    // xorshift64*
    let mut x = *state;
    if x == 0 {
        x = 0x9E3779B97F4A7C15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545F4914F6CDD1D)
}
