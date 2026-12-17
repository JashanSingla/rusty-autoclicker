# Rusty AutoClick (Rust + GPUI)

A lightweight native Linux autoclicker built in Rust with a GPUI liquid-glass UI and a direct Linux `uinput` backend (no `ydotool`, no X11 automation tools, no desktop extension).

![Rusty AutoClick liquid glass UI](assets/screenshot.png)

## What it does

- Native GPUI desktop app with a liquid-glass UI
- Manual target coordinates (X/Y)
- Coordinate picker overlay (fullscreen overlay on selected display)
- Configurable interval (minutes + seconds)
- Optional random interval (min/max seconds)
- Click count (`0` or "Infinite" for unlimited)
- Mouse button selection (left/right/middle)
- Test click
- Start / Pause / Resume / Stop
- Interruptible stop/pause (stop wakes the worker and releases pressed buttons)
- Progress/status display
- Optional visual flash / terminal-bell click feedback (disabled by default)
- GNOME Wayland global-control workaround via CLI/socket (`--toggle-pause`, `--stop`, `--start`)
- Saves config to `~/.config/autoclick/config.toml`

## Important platform notes (read this)

This project is **pure Rust application code** and uses the Linux kernel `uinput` interface directly, but there are still platform/security realities:

- **Wayland (GNOME) does not allow arbitrary global pointer control** for normal apps. This app works around that by creating a virtual pointer device via `uinput`.
- Because it uses a virtual input device, it can generate real clicks system-wide, but coordinate behavior can vary depending on compositor/session/display setup.
- The "Pick" button opens a fullscreen overlay and records the clicked position as global coordinates (`display origin + click position`). On some setups you may still need to manually adjust X/Y.
- A true always-on-top floating target circle that follows the pointer globally is not reliably possible on GNOME Wayland without compositor-specific integration. This version implements a practical picker + manual coordinates workflow.

## Download

Prebuilt Linux packages are available on the [GitHub Releases](https://github.com/JashanSingla/rusty-autoclicker/releases) page:

- **AppImage** (`Rusty-Autoclicker-<version>-x86_64.AppImage`)
- **Debian package** (`autoclick_<version>_amd64.deb`)

After downloading the AppImage:

```bash
chmod +x Rusty-Autoclicker-*.AppImage
./Rusty-Autoclicker-*.AppImage
```

## Build

### Dependencies

You need Rust/Cargo and the normal GPUI Linux build dependencies (Mesa/Vulkan/Wayland/X11 dev packages etc.). On this machine they were already installed.

Build:

```bash
cargo build --release
```

Run (dev):

```bash
cargo run
```

## Permissions for `/dev/uinput` (recommended)

The app needs write access to `/dev/uinput`.

### Safer setup (recommended): dedicated `uinput` group + udev rule

1. Create group and add your user:

```bash
sudo groupadd -f uinput
sudo usermod -aG uinput $USER
```

2. Create a udev rule (example `/etc/udev/rules.d/99-uinput.rules`):

```bash
KERNEL=="uinput", MODE="0660", GROUP="uinput", OPTIONS+="static_node=uinput"
```

3. Reload rules and load module:

```bash
sudo udevadm control --reload-rules
sudo udevadm trigger
sudo modprobe uinput
```

4. Log out and back in (or reboot) so group membership applies.

### Temporary/testing (less ideal)

You may run the app with elevated privileges for a quick local test, but prefer the udev/group approach for normal use.

## Global shortcuts on GNOME Wayland

GNOME Wayland does not let normal apps register global hotkeys. Rusty AutoClick exposes a local control socket and CLI commands so you can bind GNOME custom shortcuts:

```bash
autoclick --toggle-pause
autoclick --stop
autoclick --start
```

Example: **Settings → Keyboard → Keyboard Shortcuts → Custom Shortcuts** and point a shortcut to the installed binary with one of the flags above.

## How it works

- UI: GPUI
- Timer/control loop: Rust std threads + atomics/mutex/condvar state (interruptible stop/pause)
- Input backend: direct `/dev/uinput` ioctls + `input_event` writes
- Device type: virtual absolute pointer (`EV_ABS` + `ABS_X`/`ABS_Y`) + button events (`BTN_LEFT/RIGHT/MIDDLE`)
- Global control hook: local unix socket + CLI flags (`--toggle-pause`, `--stop`, `--start`) for GNOME custom shortcuts

## Project layout

```text
src/
  main.rs        # app entrypoint
  ui.rs          # GPUI UI + picker overlay
  autoclick.rs   # worker thread / timer / state machine
  config.rs      # config load/save (TOML)
  input/
    mod.rs
    mouse.rs     # click request/screen types
    uinput.rs    # direct kernel uinput backend
```

## Packaging

Helper scripts:

```bash
./scripts/package-deb.sh
APPIMAGETOOL=/path/to/appimagetool ./scripts/package-appimage.sh
```

Outputs are written to `dist/`.

## Notes / limitations

- No in-app global hotkey capture (Wayland limitation). Use GNOME custom shortcuts with `autoclick --toggle-pause` / `autoclick --stop` / `autoclick --start`.
- No tray indicator (would require a resident background process/service on GNOME; intentionally skipped).
- No per-click cursor restore logic (the virtual device moves pointer to target before clicking).
- Coordinate mapping is based on desktop layout bounds reported by GPUI (origin + size). Use **Pick** + **Test click** on multi-monitor/fractional-scaling setups. Fractional scaling / mixed-DPI multi-monitor setups may still need manual verification/adjustment.
- Real click injection requires write access to `/dev/uinput`.
