use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCommand {
    TogglePause,
    Stop,
    Start,
}

impl ControlCommand {
    pub fn as_str(self) -> &'static str {
        match self {
            ControlCommand::TogglePause => "toggle-pause",
            ControlCommand::Stop => "stop",
            ControlCommand::Start => "start",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "toggle-pause" => Some(ControlCommand::TogglePause),
            "stop" => Some(ControlCommand::Stop),
            "start" => Some(ControlCommand::Start),
            _ => None,
        }
    }
}

pub fn socket_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(dir).join("autoclick.sock");
    }
    std::env::temp_dir().join("autoclick.sock")
}

pub fn send_command(cmd: ControlCommand) -> Result<(), String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|e| {
        format!(
            "Could not connect to running AutoClick instance at {}: {e}",
            path.display()
        )
    })?;
    stream.set_write_timeout(Some(Duration::from_secs(1))).ok();
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok();
    stream
        .write_all(cmd.as_str().as_bytes())
        .map_err(|e| format!("Failed to send command: {e}"))?;
    stream
        .write_all(b"\n")
        .map_err(|e| format!("Failed to send command: {e}"))?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    Ok(())
}

pub fn start_listener() -> Result<Receiver<ControlCommand>, String> {
    let path = socket_path();
    if path.exists() {
        // Best-effort stale socket cleanup.
        let _ = fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path)
        .map_err(|e| format!("Failed to create control socket {}: {e}", path.display()))?;
    // Not critical if this fails; socket still works.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }

    let (tx, rx) = mpsc::channel();
    let cleanup_path = path.clone();
    std::thread::Builder::new()
        .name("autoclick-control-socket".to_string())
        .spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 128];
                let n = match stream.read(&mut buf) {
                    Ok(0) | Err(_) => continue,
                    Ok(n) => n,
                };
                let msg = String::from_utf8_lossy(&buf[..n]);
                if let Some(cmd) = ControlCommand::parse(&msg) {
                    let _ = tx.send(cmd);
                    let _ = stream.write_all(b"ok\n");
                } else {
                    let _ = stream.write_all(b"unknown-command\n");
                }
            }
            let _ = fs::remove_file(cleanup_path);
        })
        .map_err(|e| format!("Failed to spawn control socket thread: {e}"))?;

    Ok(rx)
}
