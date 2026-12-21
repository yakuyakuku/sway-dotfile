use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

pub const POPUP_SOCKETS: &[&str] = &[
    "calendar_popup",
    "battery_popup",
    "notif_popup",
    "tailscale_popup",
    "tray_overflow_popup",
    "display_popup",
    "usb_popup",
    "control_center",
];

pub fn uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn socket_path(name: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/{}_{}.sock", name, uid()))
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Ask any other open Waybar dropdown popup to close.
pub fn close_other_popups(current_name: &str) {
    for &name in POPUP_SOCKETS {
        if name == current_name {
            continue;
        }
        let path = socket_path(name);
        if !path.exists() {
            continue;
        }
        if let Ok(mut stream) = UnixStream::connect(&path) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = stream.write_all(b"close");
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Try to send a message to an already-running instance of `name`.
/// Returns `true` if an existing instance received the message (caller should exit).
pub fn try_send_to_existing(name: &str, msg: &str) -> bool {
    let path = socket_path(name);
    if !path.exists() {
        return false;
    }
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
        if stream.write_all(msg.as_bytes()).is_ok() {
            return true;
        }
    }
    let _ = fs::remove_file(&path);
    false
}

/// Remove a popup socket file on exit.
pub fn remove_socket(name: &str) {
    let _ = fs::remove_file(socket_path(name));
}

/// Guard that cleans up the socket file when dropped.
pub struct SocketGuard {
    name: String,
}

impl SocketGuard {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
        }
    }
}

impl Drop for SocketGuard {
    fn drop(&mut self) {
        remove_socket(&self.name);
    }
}

/// Spawn a blocking UNIX socket listener thread that forwards received commands into a channel.
pub fn spawn_ipc_listener(
    name: &'static str,
) -> iced::Subscription<String> {
    iced::Subscription::run_with(name, |name| {
        let sock_name = *name;
        iced::stream::channel(16, move |mut output: futures::channel::mpsc::Sender<String>| async move {
            use futures::SinkExt;
            let path = socket_path(sock_name);
            let _ = fs::remove_file(&path);
            let listener = match UnixListener::bind(&path) {
                Ok(l) => l,
                Err(_) => return,
            };
            let _ = listener.set_nonblocking(true);

            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                        let mut buf = [0u8; 256];
                        if let Ok(n) = stream.read(&mut buf) {
                            let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                            if !cmd.is_empty() {
                                let should_stop = matches!(cmd.as_str(), "toggle" | "close" | "quit");
                                let _ = output.send(cmd).await;
                                if should_stop {
                                    break;
                                }
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        tokio::time::sleep(Duration::from_millis(40)).await;
                    }
                    Err(_) => break,
                }
            }
        })
    })
}
