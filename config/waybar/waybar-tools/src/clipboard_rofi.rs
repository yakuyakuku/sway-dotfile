use crate::cmd::{run_capture, run_capture_bytes, run_with_stdin};
use crate::ipc::home_dir;
use std::io::Write;
use std::process::{Command, Stdio};

pub fn run() {
    let list = run_capture("cliphist", &["list"]);
    if !list.success || list.stdout.is_empty() {
        return;
    }

    let theme_path = home_dir().join(".config/rofi/clipboard.rasi");
    let theme_str = theme_path.to_string_lossy().to_string();

    let Ok(mut rofi) = Command::new("rofi")
        .args([
            "-dmenu",
            "-theme",
            &theme_str,
            "-p",
            "󰆏",
            "-kb-custom-1",
            "Shift+Delete",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    else {
        return;
    };

    if let Some(mut stdin) = rofi.stdin.take() {
        let _ = stdin.write_all(list.stdout.as_bytes());
    }

    let Ok(out) = rofi.wait_with_output() else {
        return;
    };
    let selected = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if selected.is_empty() {
        return;
    }

    if out.status.code() == Some(10) {
        let _ = run_with_stdin("cliphist", &["delete"], format!("{selected}\n").as_bytes());
    } else if out.status.success() {
        if let Some(cid) = selected.split('\t').next() {
            if let Some(decoded) = run_capture_bytes("cliphist", &["decode", cid]) {
                let _ = run_with_stdin("wl-copy", &[], &decoded);
            }
        }
    }
}
