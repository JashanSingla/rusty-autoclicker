use crate::config::MouseButton;
use crate::input::mouse::ClickRequest;
use std::ffi::CString;
use std::fs::OpenOptions;
use std::io;
use std::mem;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

// Event types
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;

const BUS_USB: u16 = 0x03;

const UINPUT_MAX_NAME_SIZE: usize = 80;

// ioctl numbers from linux/uinput.h on x86_64
const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564; // _IOW('U', 100, int)
const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565; // _IOW('U', 101, int)
const UI_SET_ABSBIT: libc::c_ulong = 0x4004_5567; // _IOW('U', 103, int)
const UI_DEV_CREATE: libc::c_ulong = 0x5501; // _IO('U', 1)
const UI_DEV_DESTROY: libc::c_ulong = 0x5502; // _IO('U', 2)
const UI_DEV_SETUP: libc::c_ulong = 0x405c_5503; // _IOW('U', 3, struct uinput_setup)
const UI_ABS_SETUP: libc::c_ulong = 0x401c_5504; // _IOW('U', 4, struct uinput_abs_setup)

#[repr(C)]
#[derive(Clone, Copy)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UinputSetup {
    id: InputId,
    name: [u8; UINPUT_MAX_NAME_SIZE],
    ff_effects_max: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct InputAbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UinputAbsSetup {
    code: u16,
    // padding to align absinfo (matches kernel struct layout)
    _pad: u16,
    absinfo: InputAbsInfo,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct InputEvent {
    tv_sec: libc::time_t,
    tv_usec: libc::suseconds_t,
    type_: u16,
    code: u16,
    value: i32,
}

pub struct UinputMouse {
    fd: std::fs::File,
    pressed_button: Option<u16>,
}

impl UinputMouse {
    pub fn new(screen_width: i32, screen_height: i32) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")
            .map_err(|e| map_open_error(e))?;

        let fd = file.as_raw_fd();

        unsafe {
            ioctl_simple(fd, UI_SET_EVBIT, EV_KEY as libc::c_ulong)
                .map_err(|e| format!("UI_SET_EVBIT EV_KEY failed: {e}"))?;
            ioctl_simple(fd, UI_SET_KEYBIT, BTN_LEFT as libc::c_ulong)
                .map_err(|e| format!("UI_SET_KEYBIT BTN_LEFT failed: {e}"))?;
            ioctl_simple(fd, UI_SET_KEYBIT, BTN_RIGHT as libc::c_ulong)
                .map_err(|e| format!("UI_SET_KEYBIT BTN_RIGHT failed: {e}"))?;
            ioctl_simple(fd, UI_SET_KEYBIT, BTN_MIDDLE as libc::c_ulong)
                .map_err(|e| format!("UI_SET_KEYBIT BTN_MIDDLE failed: {e}"))?;

            ioctl_simple(fd, UI_SET_EVBIT, EV_ABS as libc::c_ulong)
                .map_err(|e| format!("UI_SET_EVBIT EV_ABS failed: {e}"))?;
            ioctl_simple(fd, UI_SET_ABSBIT, ABS_X as libc::c_ulong)
                .map_err(|e| format!("UI_SET_ABSBIT ABS_X failed: {e}"))?;
            ioctl_simple(fd, UI_SET_ABSBIT, ABS_Y as libc::c_ulong)
                .map_err(|e| format!("UI_SET_ABSBIT ABS_Y failed: {e}"))?;
            ioctl_simple(fd, UI_SET_EVBIT, EV_SYN as libc::c_ulong)
                .map_err(|e| format!("UI_SET_EVBIT EV_SYN failed: {e}"))?;

            // Intentionally do not set INPUT_PROP_DIRECT/POINTER: we want a generic absolute pointer mapped to desktop coords.

            let mut setup = UinputSetup {
                id: InputId {
                    bustype: BUS_USB,
                    vendor: 0x1234,
                    product: 0x5678,
                    version: 1,
                },
                name: [0; UINPUT_MAX_NAME_SIZE],
                ff_effects_max: 0,
            };
            let name = b"AutoClick Virtual Pointer";
            let n = name.len().min(UINPUT_MAX_NAME_SIZE - 1);
            setup.name[..n].copy_from_slice(&name[..n]);

            ioctl_ptr(
                fd,
                UI_DEV_SETUP,
                &setup as *const UinputSetup as *const libc::c_void,
            )
            .map_err(|e| format!("UI_DEV_SETUP failed: {e}"))?;

            let abs_x = UinputAbsSetup {
                code: ABS_X,
                _pad: 0,
                absinfo: InputAbsInfo {
                    value: 0,
                    minimum: 0,
                    maximum: (screen_width - 1).max(1),
                    fuzz: 0,
                    flat: 0,
                    resolution: 1,
                },
            };
            ioctl_ptr(
                fd,
                UI_ABS_SETUP,
                &abs_x as *const UinputAbsSetup as *const libc::c_void,
            )
            .map_err(|e| format!("UI_ABS_SETUP ABS_X failed: {e}"))?;

            let abs_y = UinputAbsSetup {
                code: ABS_Y,
                _pad: 0,
                absinfo: InputAbsInfo {
                    value: 0,
                    minimum: 0,
                    maximum: (screen_height - 1).max(1),
                    fuzz: 0,
                    flat: 0,
                    resolution: 1,
                },
            };
            ioctl_ptr(
                fd,
                UI_ABS_SETUP,
                &abs_y as *const UinputAbsSetup as *const libc::c_void,
            )
            .map_err(|e| format!("UI_ABS_SETUP ABS_Y failed: {e}"))?;

            ioctl_simple(fd, UI_DEV_CREATE, 0).map_err(|e| format!("UI_DEV_CREATE failed: {e}"))?;
        }

        // Give the kernel/input stack time to create the device.
        thread::sleep(Duration::from_millis(300));

        Ok(Self {
            fd: file,
            pressed_button: None,
        })
    }

    pub fn click(&mut self, req: &ClickRequest) -> Result<(), String> {
        self.click_interruptible(req, None)
    }

    pub fn click_interruptible(
        &mut self,
        req: &ClickRequest,
        stop: Option<&Arc<AtomicBool>>,
    ) -> Result<(), String> {
        let (dx, dy) = req.layout.to_device_coords(req.x, req.y);
        let (x, y) = req.layout.clamp_device_coords(dx, dy);
        let btn = match req.button {
            MouseButton::Left => BTN_LEFT,
            MouseButton::Right => BTN_RIGHT,
            MouseButton::Middle => BTN_MIDDLE,
        };

        self.emit(EV_ABS, ABS_X, x)?;
        self.emit(EV_ABS, ABS_Y, y)?;
        self.emit(EV_SYN, SYN_REPORT, 0)?;
        if interruptible_sleep(Duration::from_millis(20), stop) {
            let _ = self.release_all();
            return Err("Stopped.".to_string());
        }

        self.pressed_button = Some(btn);
        self.emit(EV_KEY, btn, 1)?;
        self.emit(EV_SYN, SYN_REPORT, 0)?;
        if interruptible_sleep(Duration::from_millis(35), stop) {
            let _ = self.release_all();
            return Err("Stopped.".to_string());
        }

        self.emit(EV_KEY, btn, 0)?;
        self.pressed_button = None;
        self.emit(EV_SYN, SYN_REPORT, 0)?;
        if interruptible_sleep(Duration::from_millis(20), stop) {
            let _ = self.release_all();
            return Err("Stopped.".to_string());
        }
        Ok(())
    }

    pub fn release_all(&mut self) -> Result<(), String> {
        // Release any tracked pressed button first.
        self.release_pressed()?;
        // Also send defensive releases for common buttons.
        for btn in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE] {
            self.emit(EV_KEY, btn, 0)?;
        }
        self.emit(EV_SYN, SYN_REPORT, 0)?;
        Ok(())
    }

    fn release_pressed(&mut self) -> Result<(), String> {
        if let Some(btn) = self.pressed_button.take() {
            self.emit(EV_KEY, btn, 0)?;
            self.emit(EV_SYN, SYN_REPORT, 0)?;
        }
        Ok(())
    }

    fn emit(&self, type_: u16, code: u16, value: i32) -> Result<(), String> {
        let ev = InputEvent {
            tv_sec: 0,
            tv_usec: 0,
            type_,
            code,
            value,
        };
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &ev as *const InputEvent as *const u8,
                mem::size_of::<InputEvent>(),
            )
        };
        let fd = self.fd.as_raw_fd();
        let written =
            unsafe { libc::write(fd, bytes.as_ptr() as *const libc::c_void, bytes.len()) };
        if written < 0 {
            return Err(format!(
                "write input_event failed: {}",
                io::Error::last_os_error()
            ));
        }
        if (written as usize) != bytes.len() {
            return Err(format!("short write: {} of {}", written, bytes.len()));
        }
        Ok(())
    }
}

impl Drop for UinputMouse {
    fn drop(&mut self) {
        // Ensure we don't leave a stuck button if we're interrupted mid-click.
        let _ = self.release_all();
        unsafe {
            let _ = ioctl_simple(self.fd.as_raw_fd(), UI_DEV_DESTROY, 0);
        }
        // small delay helps some compositors clean up device
        thread::sleep(Duration::from_millis(50));
    }
}

fn interruptible_sleep(duration: Duration, stop: Option<&Arc<AtomicBool>>) -> bool {
    let start = Instant::now();
    loop {
        if let Some(stop) = stop {
            if stop.load(Ordering::Relaxed) {
                return true;
            }
        }
        let elapsed = start.elapsed();
        if elapsed >= duration {
            return false;
        }
        let remaining = duration - elapsed;
        // Short poll interval so Stop feels immediate.
        thread::sleep(std::cmp::min(remaining, Duration::from_millis(5)));
    }
}

unsafe fn ioctl_simple(
    fd: RawFd,
    req: libc::c_ulong,
    value: libc::c_ulong,
) -> Result<(), io::Error> {
    let ret = unsafe { libc::ioctl(fd, req as _, value) };
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

unsafe fn ioctl_ptr(
    fd: RawFd,
    req: libc::c_ulong,
    ptr: *const libc::c_void,
) -> Result<(), io::Error> {
    let ret = unsafe { libc::ioctl(fd, req as _, ptr) };
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn map_open_error(e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => {
            "Permission denied opening /dev/uinput. Add a udev rule granting access to a dedicated group (recommended: `uinput`) or run with appropriate permissions. Do not grant broad input device access unless you understand the risk.".to_string()
        }
        io::ErrorKind::NotFound => {
            "/dev/uinput not found. Ensure the uinput kernel module is loaded (e.g. `sudo modprobe uinput`).".to_string()
        }
        _ => format!("Failed to open /dev/uinput: {e}"),
    }
}

// Silence unused warning for CString import if not used in future; keep minimal.
#[allow(dead_code)]
fn _unused() {
    let _ = CString::new("x");
}
