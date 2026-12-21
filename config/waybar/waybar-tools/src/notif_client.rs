use crate::ipc::socket_path;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

fn ensure_daemon() -> bool {
    let sock = socket_path("notif_popup");
    if sock.exists() && UnixStream::connect(&sock).is_ok() {
        return true;
    }

    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return false,
    };

    if Command::new(exe)
        .arg("notif-daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_err()
    {
        return false;
    }

    for _ in 0..30 {
        thread::sleep(Duration::from_millis(100));
        if sock.exists() && UnixStream::connect(&sock).is_ok() {
            return true;
        }
    }
    false
}

fn send_command(cmd: &str) {
    if !ensure_daemon() {
        return;
    }
    let sock = socket_path("notif_popup");
    if let Ok(mut stream) = UnixStream::connect(&sock) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
        if stream.write_all(cmd.as_bytes()).is_ok() && cmd == "status" {
            let mut buf = String::new();
            let _ = stream.read_to_string(&mut buf);
            let trimmed = buf.trim();
            if !trimmed.is_empty() {
                println!("{trimmed}");
            }
        }
    }
}

fn watch() {
    let fallback = r#"{"text":"󰂚","tooltip":"Notifications\nStarting daemon...","class":["empty"]}"#;
    let sock = socket_path("notif_popup");

    loop {
        if !sock.exists() {
            ensure_daemon();
        }
        match UnixStream::connect(&sock) {
            Ok(mut stream) => {
                if stream.write_all(b"subscribe").is_err() {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                let reader = BufReader::new(stream);
                for line in reader.lines() {
                    match line {
                        Ok(l) => {
                            let trimmed = l.trim();
                            if !trimmed.is_empty() {
                                let mut out = io::stdout().lock();
                                if writeln!(out, "{trimmed}").is_err() || out.flush().is_err() {
                                    return;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            Err(_) => {
                let mut out = io::stdout().lock();
                if writeln!(out, "{fallback}").is_err() || out.flush().is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(1500));
            }
        }
    }
}

pub fn run(args: &[String]) {
    let arg = args.first().map(|s| s.as_str()).unwrap_or("toggle");
    if arg == "--watch" || arg == "watch" {
        watch();
    } else {
        send_command(arg);
    }
}
