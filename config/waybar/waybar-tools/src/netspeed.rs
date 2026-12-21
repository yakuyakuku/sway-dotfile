use serde::Serialize;
use std::fs;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

const VIRTUAL_PREFIXES: &[&str] = &[
    "lo",
    "tailscale",
    "tun",
    "tap",
    "docker",
    "veth",
    "virbr",
    "br-",
    "wg",
];

#[derive(Serialize)]
struct WaybarOut<'a> {
    text: &'a str,
    tooltip: &'a str,
    class: &'a str,
}

fn get_default_interface() -> Option<String> {
    let content = fs::read_to_string("/proc/net/route").ok()?;
    let mut candidates: Vec<(bool, u32, String)> = Vec::new();
    for line in content.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 8 {
            continue;
        }
        let iface = parts[0];
        let dest = parts[1];
        if dest != "00000000" {
            continue;
        }
        let flags = u32::from_str_radix(parts[3], 16).unwrap_or(0);
        if (flags & 0x1) == 0 {
            continue;
        }
        let metric = parts[6].parse::<u32>().unwrap_or(u32::MAX);
        let is_virtual = VIRTUAL_PREFIXES.iter().any(|p| iface.starts_with(p));
        candidates.push((is_virtual, metric, iface.to_string()));
    }
    candidates.sort();
    candidates.into_iter().next().map(|(_, _, iface)| iface)
}

fn read_iface_bytes(iface: &str) -> Option<(u64, u64)> {
    let content = fs::read_to_string("/proc/net/dev").ok()?;
    for line in content.lines() {
        let Some((name, stats)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == iface {
            let cols: Vec<&str> = stats.split_whitespace().collect();
            if cols.len() >= 9 {
                let rx = cols[0].parse::<u64>().ok()?;
                let tx = cols[8].parse::<u64>().ok()?;
                return Some((rx, tx));
            }
        }
    }
    None
}

fn format_total(num_bytes: u64) -> String {
    if num_bytes >= 1_000_000_000 {
        format!("{:.2} GB", num_bytes as f64 / 1_000_000_000.0)
    } else {
        format!("{:.1} MB", num_bytes as f64 / 1_000_000.0)
    }
}

fn emit(text: &str, tooltip: &str, css_class: &str) -> bool {
    let payload = WaybarOut {
        text,
        tooltip,
        class: css_class,
    };
    let Ok(json) = serde_json::to_string(&payload) else {
        return true;
    };
    let mut stdout = io::stdout().lock();
    if writeln!(stdout, "{json}").is_err() || stdout.flush().is_err() {
        return false;
    }
    true
}

pub fn run() {
    let mut prev_iface: Option<String> = None;
    let mut prev_rx: u64 = 0;
    let mut prev_tx: u64 = 0;
    let mut prev_time = Instant::now();

    loop {
        let iface = get_default_interface();
        let now = Instant::now();

        let Some(iface) = iface else {
            prev_iface = None;
            if !emit(
                "↑ 0.00  ↓ 0.00 MB/s",
                "Network: Disconnected\nNo active default route",
                "disconnected",
            ) {
                break;
            }
            prev_time = now;
            thread::sleep(Duration::from_secs(1));
            continue;
        };

        let Some((rx_bytes, tx_bytes)) = read_iface_bytes(&iface) else {
            prev_iface = None;
            let tip = format!("Interface: {iface}\nWaiting for counters...");
            if !emit("↑ 0.00  ↓ 0.00 MB/s", &tip, "idle") {
                break;
            }
            prev_time = now;
            thread::sleep(Duration::from_secs(1));
            continue;
        };

        let dt = now.duration_since(prev_time).as_secs_f64();
        let (rx_bps, tx_bps) = if prev_iface.as_deref() != Some(iface.as_str()) || dt <= 0.0 || dt > 5.0 {
            prev_iface = Some(iface.clone());
            (0.0, 0.0)
        } else {
            let rx_diff = rx_bytes.saturating_sub(prev_rx) as f64;
            let tx_diff = tx_bytes.saturating_sub(prev_tx) as f64;
            (rx_diff / dt, tx_diff / dt)
        };

        prev_rx = rx_bytes;
        prev_tx = tx_bytes;
        prev_time = now;

        let rx_mb = rx_bps / 1_000_000.0;
        let tx_mb = tx_bps / 1_000_000.0;
        let css_class = if rx_mb >= 0.05 || tx_mb >= 0.05 {
            "active"
        } else {
            "idle"
        };

        let text = format!("↑ {tx_mb:.2}  ↓ {rx_mb:.2} MB/s");
        let tooltip = format!(
            "Interface: {iface}\n↓ Download: {rx_mb:.2} MB/s ({:.1} KB/s)\n↑ Upload:   {tx_mb:.2} MB/s ({:.1} KB/s)\nTotal RX: {} | TX: {}",
            rx_bps / 1_000.0,
            tx_bps / 1_000.0,
            format_total(rx_bytes),
            format_total(tx_bytes),
        );

        if !emit(&text, &tooltip, css_class) {
            break;
        }
        thread::sleep(Duration::from_secs(1));
    }
}
