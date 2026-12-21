use std::io::Write;
use std::process::{Command, Stdio};

pub struct CmdOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_capture(prog: &str, args: &[&str]) -> CmdOutput {
    match Command::new(prog).args(args).output() {
        Ok(out) => CmdOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        },
        Err(e) => CmdOutput {
            success: false,
            stdout: String::new(),
            stderr: e.to_string(),
        },
    }
}

pub fn run_capture_timeout(secs: u64, prog: &str, args: &[&str]) -> CmdOutput {
    let secs_s = secs.to_string();
    let mut full_args: Vec<&str> = Vec::with_capacity(args.len() + 4);
    full_args.push("-k");
    full_args.push("2");
    full_args.push(&secs_s);
    full_args.push(prog);
    full_args.extend_from_slice(args);
    match Command::new("timeout").args(&full_args).output() {
        Ok(out) => CmdOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        },
        Err(_) => run_capture(prog, args),
    }
}

pub fn run_capture_bytes(prog: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(prog).args(args).output().ok()?;
    if out.status.success() {
        Some(out.stdout)
    } else {
        None
    }
}

pub fn run_with_stdin(prog: &str, args: &[&str], input: &[u8]) -> bool {
    if let Ok(mut child) = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(input);
        }
        return child.wait().map(|s| s.success()).unwrap_or(false);
    }
    false
}

pub fn spawn_detached(prog: &str, args: &[&str]) {
    let _ = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn spawn_shell_detached(cmd: &str) {
    spawn_detached("sh", &["-c", cmd]);
}

pub fn which(prog: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(':') {
            let candidate = std::path::Path::new(dir).join(prog);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

/// Run a blocking closure on a detached OS thread so it never stalls Tokio's
/// `Runtime::drop` when a popup exits while a slow command (e.g. `bluetoothctl
/// --timeout 6 scan on`, `nmcli`, `cliphist`, `tailscale`) is still running.
pub async fn run_bg<T, F>(f: F) -> T
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.await.expect("background worker panicked")
}
