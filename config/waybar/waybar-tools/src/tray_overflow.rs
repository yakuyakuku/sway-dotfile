use crate::cmd::{run_capture_bytes, run_capture_timeout, which};
use crate::ipc::{self, SocketGuard};
use crate::theme;
use futures::StreamExt;
use iced::widget::{button, column, container, image, mouse_area, row, scrollable, text, Space};
use iced::{Alignment, ContentFit, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Structure, Value as ZValue};

const DAEMON_SOCK: &str = "tray_daemon";
const POPUP_SOCK: &str = "tray_overflow_popup";

// Waybar geometry constants calibrated to config.jsonc + style.css (logical CSS px)
const CLOCK_HALF_W: i32 = 86; // center clock half-width incl. padding
const SAFETY_GAP: i32 = 24; // minimum gap kept between right modules and center clock
const BASE_RIGHT_W: i32 = 578; // system + audio + mic + bt(base) + net + notif + clip + power + spacing
const BACKLIGHT_W: i32 = 57;
const BATTERY_W: i32 = 59;
const TAILSCALE_W: i32 = 29;
const TRAY_ICON_W: i32 = 15; // config.jsonc tray.icon-size
const TRAY_SPACING: i32 = 8; // config.jsonc tray.spacing
const TRAY_BASE_PAD: i32 = 14; // #tray padding (12) + bar module spacing (2)
const CHEVRON_W: i32 = 28; // #custom-tray-overflow icon + padding + bar spacing

// ---------------- Shared Wire Types ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OverflowItemRef {
    id: String,
    bus_name: String,
    object_path: String,
    title: String,
}

#[derive(Debug, Clone, Serialize)]
struct WaybarOut {
    text: String,
    tooltip: String,
    class: String,
}

#[derive(Debug, Clone, Serialize)]
struct DebugInfo {
    screen_width: i32,
    available_right: i32,
    non_tray_right_w: i32,
    available_for_tray: i32,
    max_no_overflow: usize,
    max_with_overflow: usize,
    active_count: usize,
    bar_items: Vec<String>,
    overflow_items: Vec<String>,
}

// ---------------- Variable Screen Resolution & Dynamic Width ----------------

fn detect_bar_logical_width() -> i32 {
    // 1. Sway: rect.width is already in logical pixels (physical / scale).
    // Use the minimum active output width so Waybar never touches the clock on any monitor.
    let res = run_capture_timeout(2, "swaymsg", &["-t", "get_outputs"]);
    if res.success {
        if let Ok(JsonValue::Array(outputs)) = serde_json::from_str::<JsonValue>(&res.stdout) {
            let min_w = outputs
                .iter()
                .filter(|o| o.get("active").and_then(JsonValue::as_bool).unwrap_or(false))
                .filter_map(|o| o.get("rect").and_then(|r| r.get("width")).and_then(JsonValue::as_i64))
                .filter(|&w| w > 0)
                .min();
            if let Some(w) = min_w {
                return w as i32;
            }
        }
    }

    // 2. Hyprland fallback: width / scale
    if which("hyprctl") {
        let res = run_capture_timeout(2, "hyprctl", &["monitors", "-j"]);
        if res.success {
            if let Ok(JsonValue::Array(mons)) = serde_json::from_str::<JsonValue>(&res.stdout) {
                let min_w = mons
                    .iter()
                    .filter(|m| !m.get("disabled").and_then(JsonValue::as_bool).unwrap_or(false))
                    .filter_map(|m| {
                        let w = m.get("width").and_then(JsonValue::as_f64)?;
                        let s = m.get("scale").and_then(JsonValue::as_f64).unwrap_or(1.0).max(0.5);
                        let transform = m.get("transform").and_then(JsonValue::as_i64).unwrap_or(0);
                        let h = m.get("height").and_then(JsonValue::as_f64).unwrap_or(w);
                        let eff = if matches!(transform, 1 | 3 | 5 | 7) { h } else { w };
                        Some((eff / s).round() as i32)
                    })
                    .filter(|&w| w > 0)
                    .min();
                if let Some(w) = min_w {
                    return w;
                }
            }
        }
    }

    // 3. wlr-randr fallback
    if which("wlr-randr") {
        let res = run_capture_timeout(2, "wlr-randr", &["--json"]);
        if res.success {
            if let Ok(JsonValue::Array(outs)) = serde_json::from_str::<JsonValue>(&res.stdout) {
                let min_w = outs
                    .iter()
                    .filter(|o| o.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false))
                    .filter_map(|o| {
                        let scale = o.get("scale").and_then(JsonValue::as_f64).unwrap_or(1.0).max(0.5);
                        let mode = o.get("modes")?.as_array()?.iter().find(|m| {
                            m.get("current").and_then(JsonValue::as_bool).unwrap_or(false)
                        })?;
                        let w = mode.get("width")?.as_f64()?;
                        Some((w / scale).round() as i32)
                    })
                    .filter(|&w| w > 0)
                    .min();
                if let Some(w) = min_w {
                    return w;
                }
            }
        }
    }

    1920
}

fn has_backlight() -> bool {
    fs::read_dir("/sys/class/backlight")
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

fn has_battery() -> bool {
    fs::read_dir("/sys/class/power_supply")
        .map(|rd| {
            rd.flatten().any(|e| {
                e.file_name()
                    .to_str()
                    .map(|n| n.starts_with("BAT"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn bluetooth_extra_px() -> i32 {
    if !which("bluetoothctl") {
        return 0;
    }
    let res = run_capture_timeout(2, "bluetoothctl", &["devices", "Connected"]);
    if !res.success {
        return 0;
    }
    let mut max_extra = 0i32;
    for line in res.stdout.lines() {
        if let Some(rest) = line.strip_prefix("Device ") {
            let mut sp = rest.splitn(2, ' ');
            let _mac = sp.next();
            if let Some(alias) = sp.next() {
                let chars = alias.trim().chars().count() as i32;
                // "󰂱  {alias} 100%" vs base "󰂯"
                let extra = (chars * 7 + 40).min(210);
                if extra > max_extra {
                    max_extra = extra;
                }
            }
        }
    }
    max_extra
}

fn usb_extra_px() -> i32 {
    // Fast sysfs check for removable block devices (USB/SD) without spawning lsblk
    let Ok(rd) = fs::read_dir("/sys/block") else {
        return 0;
    };
    let mut count = 0usize;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name_s) = name.to_str() else { continue };
        if name_s.starts_with("loop")
            || name_s.starts_with("zram")
            || name_s.starts_with("dm-")
            || name_s.starts_with("sr")
        {
            continue;
        }
        let p = entry.path();
        let rm = fs::read_to_string(p.join("removable"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false);
        if !rm {
            continue;
        }
        let size = fs::read_to_string(p.join("size"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if size > 0 {
            count += 1;
        }
    }
    if count == 0 {
        0
    } else if count == 1 {
        112 // "󱊟  <label up to 14 chars>" + padding
    } else {
        76 // "󱊟  N USB" + padding
    }
}

fn tray_capacity(avail_px: i32) -> usize {
    // k icons take: TRAY_BASE_PAD + k*TRAY_ICON_W + (k-1)*TRAY_SPACING
    //             = (TRAY_BASE_PAD - TRAY_SPACING) + k*(TRAY_ICON_W + TRAY_SPACING)
    let first_w = TRAY_BASE_PAD + TRAY_ICON_W;
    if avail_px < first_w {
        return 0;
    }
    let step = TRAY_ICON_W + TRAY_SPACING;
    let base = TRAY_BASE_PAD - TRAY_SPACING;
    ((avail_px - base) / step).max(0) as usize
}

#[derive(Debug, Clone)]
struct LayoutMetrics {
    screen_width: i32,
    available_right: i32,
    non_tray_right_w: i32,
    available_for_tray: i32,
    max_no_overflow: usize,
    max_with_overflow: usize,
}

fn compute_layout_metrics() -> LayoutMetrics {
    let screen_width = detect_bar_logical_width();
    let available_right = (screen_width / 2) - CLOCK_HALF_W - SAFETY_GAP;

    let mut non_tray_right_w = BASE_RIGHT_W;
    if has_backlight() {
        non_tray_right_w += BACKLIGHT_W;
    }
    if has_battery() {
        non_tray_right_w += BATTERY_W;
    }
    if which("tailscale") {
        non_tray_right_w += TAILSCALE_W;
    }
    non_tray_right_w += bluetooth_extra_px();
    non_tray_right_w += usb_extra_px();

    let available_for_tray = (available_right - non_tray_right_w).max(0);
    let max_no_overflow = tray_capacity(available_for_tray);
    let max_with_overflow = tray_capacity((available_for_tray - CHEVRON_W).max(0));

    LayoutMetrics {
        screen_width,
        available_right,
        non_tray_right_w,
        available_for_tray,
        max_no_overflow,
        max_with_overflow,
    }
}

// ---------------- Daemon State & StatusNotifierWatcher ----------------

#[derive(Debug, Clone)]
struct TrackedItem {
    id: String,
    bus_name: String,
    unique_owner: String,
    object_path: String,
    passive: bool,
    title: String,
}

struct DaemonState {
    items: Vec<TrackedItem>, // insertion order: index 0 = oldest
    bar_ids: Vec<String>,
    overflow_ids: Vec<String>,
    hosts: HashMap<String, String>, // service_name -> unique_owner
    metrics: LayoutMetrics,
    last_payload: String,
    subscribers: Vec<UnixStream>,
}

impl DaemonState {
    fn new(metrics: LayoutMetrics) -> Self {
        let empty = serde_json::to_string(&WaybarOut {
            text: String::new(),
            tooltip: String::new(),
            class: "empty".to_string(),
        })
        .unwrap_or_else(|_| r#"{"text":"","tooltip":"","class":"empty"}"#.to_string());

        Self {
            items: Vec::new(),
            bar_ids: Vec::new(),
            overflow_ids: Vec::new(),
            hosts: HashMap::new(),
            metrics,
            last_payload: empty,
            subscribers: Vec::new(),
        }
    }

    fn build_payload(&self) -> String {
        if self.overflow_ids.is_empty() {
            return serde_json::to_string(&WaybarOut {
                text: String::new(),
                tooltip: String::new(),
                class: "empty".to_string(),
            })
            .unwrap_or_default();
        }

        let mut lines = Vec::new();
        lines.push(format!(
            "Hidden tray icons ({})",
            self.overflow_ids.len()
        ));
        for oid in &self.overflow_ids {
            if let Some(it) = self.items.iter().find(|i| &i.id == oid) {
                let label = if it.title.is_empty() {
                    it.bus_name.as_str()
                } else {
                    it.title.as_str()
                };
                lines.push(format!("  • {label}"));
            }
        }
        lines.push(String::new());
        lines.push("Click to open hidden tray apps".to_string());

        serde_json::to_string(&WaybarOut {
            text: "󰅀".to_string(),
            tooltip: lines.join("\n"),
            class: "has-items".to_string(),
        })
        .unwrap_or_default()
    }

    /// Recompute which items go to Waybar vs overflow.
    /// Returns `(removed_from_bar, added_to_bar)`.
    fn recompute(&mut self) -> (Vec<String>, Vec<String>) {
        let old_bar: HashSet<String> = self.bar_ids.iter().cloned().collect();

        // Active (non-Passive) items consume space on Waybar.
        let active_indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.passive)
            .map(|(idx, _)| idx)
            .collect();

        let active_count = active_indices.len();
        let overflow_set: HashSet<usize> = if active_count <= self.metrics.max_no_overflow {
            HashSet::new()
        } else {
            let keep_on_bar = self.metrics.max_with_overflow.min(active_count.saturating_sub(1));
            let overflow_count = active_count - keep_on_bar;
            // Put the OLDEST `overflow_count` active items into overflow!
            active_indices.into_iter().take(overflow_count).collect()
        };

        let mut new_bar = Vec::new();
        let mut new_overflow = Vec::new();
        for (idx, it) in self.items.iter().enumerate() {
            if overflow_set.contains(&idx) {
                new_overflow.push(it.id.clone());
            } else {
                new_bar.push(it.id.clone());
            }
        }

        let new_bar_set: HashSet<String> = new_bar.iter().cloned().collect();
        let removed: Vec<String> = self
            .bar_ids
            .iter()
            .filter(|id| !new_bar_set.contains(*id))
            .cloned()
            .collect();
        let added: Vec<String> = new_bar
            .iter()
            .filter(|id| !old_bar.contains(*id))
            .cloned()
            .collect();

        self.bar_ids = new_bar;
        self.overflow_ids = new_overflow;

        let payload = self.build_payload();
        if payload != self.last_payload {
            self.last_payload = payload.clone();
            let line = format!("{payload}\n");
            self.subscribers
                .retain_mut(|s| s.write_all(line.as_bytes()).is_ok());
        }

        (removed, added)
    }

    fn overflow_refs(&self) -> Vec<OverflowItemRef> {
        self.overflow_ids
            .iter()
            .filter_map(|oid| self.items.iter().find(|i| &i.id == oid))
            .map(|it| OverflowItemRef {
                id: it.id.clone(),
                bus_name: it.bus_name.clone(),
                object_path: it.object_path.clone(),
                title: it.title.clone(),
            })
            .collect()
    }

    fn debug_info(&self) -> DebugInfo {
        let active_count = self.items.iter().filter(|i| !i.passive).count();
        DebugInfo {
            screen_width: self.metrics.screen_width,
            available_right: self.metrics.available_right,
            non_tray_right_w: self.metrics.non_tray_right_w,
            available_for_tray: self.metrics.available_for_tray,
            max_no_overflow: self.metrics.max_no_overflow,
            max_with_overflow: self.metrics.max_with_overflow,
            active_count,
            bar_items: self.bar_ids.clone(),
            overflow_items: self.overflow_ids.clone(),
        }
    }
}

async fn fetch_item_basic(conn: &zbus::Connection, bus_name: &str, object_path: &str) -> (bool, String) {
    let fut = async {
        let Ok(proxy) = zbus::Proxy::new(
            conn,
            bus_name.to_string(),
            object_path.to_string(),
            "org.kde.StatusNotifierItem",
        )
        .await
        else {
            return (false, String::new());
        };

        let status = proxy
            .get_property::<String>("Status")
            .await
            .unwrap_or_else(|_| "Active".to_string());
        let passive = status.eq_ignore_ascii_case("Passive");

        let title = proxy
            .get_property::<String>("Title")
            .await
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| None);

        let title = if let Some(t) = title {
            t
        } else {
            let tt = proxy
                .get_property::<(String, Vec<(i32, i32, Vec<u8>)>, String, String)>("ToolTip")
                .await
                .ok()
                .map(|t| t.2)
                .filter(|s| !s.trim().is_empty());
            if let Some(t) = tt {
                t
            } else {
                proxy
                    .get_property::<String>("Id")
                    .await
                    .unwrap_or_default()
            }
        };

        (passive, title.trim().to_string())
    };

    tokio::time::timeout(Duration::from_millis(450), fut)
        .await
        .unwrap_or((false, String::new()))
}

enum WatcherEvent {
    Recalc,
    ItemMeta {
        id: String,
        passive: bool,
        title: String,
    },
}

struct StatusNotifierWatcher {
    state: Arc<Mutex<DaemonState>>,
    conn: zbus::Connection,
    tx: tokio::sync::mpsc::UnboundedSender<WatcherEvent>,
}

async fn emit_bar_diff(
    emitter: &SignalEmitter<'_>,
    watcher: &StatusNotifierWatcher,
    removed: Vec<String>,
    added: Vec<String>,
) {
    if removed.is_empty() && added.is_empty() {
        return;
    }
    for id in &removed {
        let _ = StatusNotifierWatcher::status_notifier_item_unregistered(emitter, id).await;
    }
    for id in &added {
        let _ = StatusNotifierWatcher::status_notifier_item_registered(emitter, id).await;
    }
    let _ = watcher.registered_status_notifier_items_changed(emitter).await;
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl StatusNotifierWatcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = hdr
            .sender()
            .map(|s| s.as_str().to_string())
            .unwrap_or_default();

        let (bus_name, object_path) = if service.starts_with('/') {
            if sender.is_empty() {
                return;
            }
            (sender.clone(), service.to_string())
        } else if service.is_empty() {
            if sender.is_empty() {
                return;
            }
            (sender.clone(), "/StatusNotifierItem".to_string())
        } else {
            (service.to_string(), "/StatusNotifierItem".to_string())
        };

        let unique_owner = if bus_name.starts_with(':') {
            bus_name.clone()
        } else {
            if let Ok(dbus) = zbus::fdo::DBusProxy::new(&self.conn).await {
                if let Ok(bn) = zbus::names::BusName::try_from(bus_name.as_str()) {
                    dbus.get_name_owner(bn)
                        .await
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| sender.clone())
                } else {
                    sender.clone()
                }
            } else {
                sender.clone()
            }
        };

        let id = format!("{bus_name}{object_path}");

        // Refresh layout metrics quickly on new registration so resolution/BT changes are reflected
        let fresh_metrics = tokio::task::spawn_blocking(compute_layout_metrics)
            .await
            .ok();

        let (removed, added) = {
            let mut st = self.state.lock().unwrap();
            if let Some(m) = fresh_metrics {
                st.metrics = m;
            }
            if let Some(existing) = st.items.iter_mut().find(|i| i.id == id) {
                existing.unique_owner = unique_owner.clone();
            } else {
                st.items.push(TrackedItem {
                    id: id.clone(),
                    bus_name: bus_name.clone(),
                    unique_owner,
                    object_path: object_path.clone(),
                    passive: false,
                    title: String::new(),
                });
            }
            st.recompute()
        };

        emit_bar_diff(&emitter, self, removed, added).await;

        // Fetch title & passive status asynchronously so we never block the registering app
        let conn = self.conn.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let (passive, title) = fetch_item_basic(&conn, &bus_name, &object_path).await;
            let _ = tx.send(WatcherEvent::ItemMeta { id, passive, title });
        });
    }

    async fn register_status_notifier_host(
        &self,
        service: &str,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = hdr
            .sender()
            .map(|s| s.as_str().to_string())
            .unwrap_or_default();
        let key = if service.is_empty() {
            sender.clone()
        } else {
            service.to_string()
        };
        if key.is_empty() {
            return;
        }
        let was_empty = {
            let mut st = self.state.lock().unwrap();
            let empty = st.hosts.is_empty();
            st.hosts.insert(key, sender);
            empty
        };
        if was_empty {
            let _ = StatusNotifierWatcher::status_notifier_host_registered(&emitter).await;
            let _ = self.is_status_notifier_host_registered_changed(&emitter).await;
        }
    }

    #[zbus(property)]
    async fn registered_status_notifier_items(&self) -> Vec<String> {
        self.state.lock().unwrap().bar_ids.clone()
    }

    #[zbus(property)]
    async fn is_status_notifier_host_registered(&self) -> bool {
        !self.state.lock().unwrap().hosts.is_empty()
    }

    #[zbus(property)]
    async fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_unregistered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

fn spawn_daemon_ipc(
    state: Arc<Mutex<DaemonState>>,
    tx: tokio::sync::mpsc::UnboundedSender<WatcherEvent>,
) {
    std::thread::spawn(move || {
        let path = ipc::socket_path(DAEMON_SOCK);
        let _ = fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut buf = [0u8; 256];
            let Ok(n) = s.read(&mut buf) else { continue };
            let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
            match cmd.as_str() {
                "subscribe" => {
                    let _ = s.set_read_timeout(None);
                    let mut st = state.lock().unwrap();
                    let initial = format!("{}\n", st.last_payload);
                    if s.write_all(initial.as_bytes()).is_ok() {
                        st.subscribers.push(s);
                    }
                }
                "status" => {
                    let payload = {
                        let st = state.lock().unwrap();
                        format!("{}\n", st.last_payload)
                    };
                    let _ = s.write_all(payload.as_bytes());
                }
                "list" => {
                    let json = {
                        let st = state.lock().unwrap();
                        serde_json::to_string(&st.overflow_refs()).unwrap_or_else(|_| "[]".into())
                    };
                    let _ = s.write_all(format!("{json}\n").as_bytes());
                }
                "recalc" => {
                    let _ = tx.send(WatcherEvent::Recalc);
                    let _ = s.write_all(b"ok\n");
                }
                "debug" => {
                    let json = {
                        let st = state.lock().unwrap();
                        serde_json::to_string_pretty(&st.debug_info()).unwrap_or_default()
                    };
                    let _ = s.write_all(format!("{json}\n").as_bytes());
                }
                _ => {}
            }
        }
    });
}

fn spawn_sway_output_watcher(tx: tokio::sync::mpsc::UnboundedSender<WatcherEvent>) {
    if std::env::var_os("SWAYSOCK").is_none() || !which("swaymsg") {
        return;
    }
    std::thread::spawn(move || loop {
        let Ok(mut child) = Command::new("swaymsg")
            .args(["-m", "-t", "subscribe", r#"["output"]"#])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(_) => {
                        let _ = tx.send(WatcherEvent::Recalc);
                    }
                    Err(_) => break,
                }
            }
        }
        let _ = child.wait();
        std::thread::sleep(Duration::from_secs(2));
    });
}

pub fn run_daemon() {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    else {
        return;
    };

    rt.block_on(async move {
        let _guard = SocketGuard::new(DAEMON_SOCK);

        let initial_metrics = tokio::task::spawn_blocking(compute_layout_metrics)
            .await
            .unwrap_or(LayoutMetrics {
                screen_width: 1920,
                available_right: 850,
                non_tray_right_w: 723,
                available_for_tray: 127,
                max_no_overflow: 5,
                max_with_overflow: 4,
            });

        let state = Arc::new(Mutex::new(DaemonState::new(initial_metrics)));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<WatcherEvent>();

        let Ok(conn) = zbus::Connection::session().await else {
            eprintln!("tray-daemon: failed to connect to session D-Bus");
            return;
        };

        let watcher = StatusNotifierWatcher {
            state: state.clone(),
            conn: conn.clone(),
            tx: tx.clone(),
        };

        if let Err(e) = conn.object_server().at("/StatusNotifierWatcher", watcher).await {
            eprintln!("tray-daemon: failed to serve /StatusNotifierWatcher: {e}");
            return;
        }

        let flags = zbus::fdo::RequestNameFlags::ReplaceExisting
            | zbus::fdo::RequestNameFlags::DoNotQueue;
        match conn
            .request_name_with_flags("org.kde.StatusNotifierWatcher", flags)
            .await
        {
            Ok(zbus::fdo::RequestNameReply::PrimaryOwner | zbus::fdo::RequestNameReply::AlreadyOwner) => {}
            Ok(reply) => {
                eprintln!("tray-daemon: failed to acquire org.kde.StatusNotifierWatcher: {reply:?}");
                return;
            }
            Err(e) => {
                eprintln!("tray-daemon: org.kde.StatusNotifierWatcher unavailable: {e}");
                return;
            }
        }

        spawn_daemon_ipc(state.clone(), tx.clone());
        spawn_sway_output_watcher(tx.clone());

        // Watch D-Bus NameOwnerChanged for closing apps/hosts
        let conn_noc = conn.clone();
        let state_noc = state.clone();
        tokio::spawn(async move {
            let Ok(dbus) = zbus::fdo::DBusProxy::new(&conn_noc).await else {
                return;
            };
            let Ok(mut stream) = dbus.receive_name_owner_changed().await else {
                return;
            };
            while let Some(sig) = stream.next().await {
                let Ok(args) = sig.args() else { continue };
                let new_owner = args.new_owner.as_ref().map(|s| s.as_str()).unwrap_or("");
                if !new_owner.is_empty() {
                    continue;
                }
                let vanished = args.name.as_str();
                let (removed, added, host_became_empty) = {
                    let mut st = state_noc.lock().unwrap();
                    let before_items = st.items.len();
                    st.items
                        .retain(|it| it.bus_name != vanished && it.unique_owner != vanished);
                    let items_changed = st.items.len() != before_items;

                    let had_hosts = !st.hosts.is_empty();
                    st.hosts.retain(|k, owner| k != vanished && owner != vanished);
                    let host_empty = had_hosts && st.hosts.is_empty();

                    let (rem, add) = if items_changed {
                        st.recompute()
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    (rem, add, host_empty)
                };

                if !removed.is_empty() || !added.is_empty() || host_became_empty {
                    if let Ok(iface_ref) = conn_noc
                        .object_server()
                        .interface::<_, StatusNotifierWatcher>("/StatusNotifierWatcher")
                        .await
                    {
                        let emitter = iface_ref.signal_emitter();
                        let iface = iface_ref.get().await;
                        emit_bar_diff(emitter, &iface, removed, added).await;
                        if host_became_empty {
                            let _ = StatusNotifierWatcher::status_notifier_host_unregistered(emitter).await;
                            let _ = iface.is_status_notifier_host_registered_changed(emitter).await;
                        }
                    }
                }
            }
        });

        // Watch SNI signals (NewStatus / NewTitle / NewToolTip) to track Passive <-> Active & titles
        let conn_sni = conn.clone();
        let state_sni = state.clone();
        let tx_sni = tx.clone();
        tokio::spawn(async move {
            let Ok(dbus) = zbus::fdo::DBusProxy::new(&conn_sni).await else {
                return;
            };
            if let Ok(rule) = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.kde.StatusNotifierItem")
                .map(|b| b.build())
            {
                let _ = dbus.add_match_rule(rule).await;
            }
            let mut stream = zbus::MessageStream::from(&conn_sni);
            while let Some(Ok(msg)) = stream.next().await {
                let hdr = msg.header();
                if hdr.interface().map(|i| i.as_str()) != Some("org.kde.StatusNotifierItem") {
                    continue;
                }
                let member = hdr.member().map(|m| m.as_str()).unwrap_or("");
                if !matches!(member, "NewStatus" | "NewTitle" | "NewToolTip") {
                    continue;
                }
                let sender = hdr.sender().map(|s| s.as_str().to_string()).unwrap_or_default();
                let path = hdr.path().map(|p| p.as_str().to_string()).unwrap_or_default();
                let target = {
                    let st = state_sni.lock().unwrap();
                    st.items
                        .iter()
                        .find(|it| {
                            (it.bus_name == sender || it.unique_owner == sender)
                                && it.object_path == path
                        })
                        .map(|it| (it.id.clone(), it.bus_name.clone(), it.object_path.clone()))
                };
                if let Some((id, bus_name, obj_path)) = target {
                    let c = conn_sni.clone();
                    let t = tx_sni.clone();
                    tokio::spawn(async move {
                        let (passive, title) = fetch_item_basic(&c, &bus_name, &obj_path).await;
                        let _ = t.send(WatcherEvent::ItemMeta { id, passive, title });
                    });
                }
            }
        });

        // Periodic tick (every 3s) catches BT device connect/disconnect, USB plug/unplug,
        // tailscale install/uninstall, or compositor output changes on non-Sway setups.
        let mut tick = tokio::time::interval(Duration::from_secs(3));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = tick.tick() => {
                    let metrics = tokio::task::spawn_blocking(compute_layout_metrics).await.ok();
                    if let Some(m) = metrics {
                        let (removed, added) = {
                            let mut st = state.lock().unwrap();
                            let changed = st.metrics.screen_width != m.screen_width
                                || st.metrics.non_tray_right_w != m.non_tray_right_w
                                || st.metrics.max_no_overflow != m.max_no_overflow
                                || st.metrics.max_with_overflow != m.max_with_overflow;
                            st.metrics = m;
                            if changed {
                                st.recompute()
                            } else {
                                (Vec::new(), Vec::new())
                            }
                        };
                        if !removed.is_empty() || !added.is_empty() {
                            if let Ok(iface_ref) = conn
                                .object_server()
                                .interface::<_, StatusNotifierWatcher>("/StatusNotifierWatcher")
                                .await
                            {
                                let emitter = iface_ref.signal_emitter();
                                let iface = iface_ref.get().await;
                                emit_bar_diff(emitter, &iface, removed, added).await;
                            }
                        }
                    }
                }
                Some(ev) = rx.recv() => {
                    match ev {
                        WatcherEvent::Recalc => {
                            let metrics = tokio::task::spawn_blocking(compute_layout_metrics).await.ok();
                            let (removed, added) = {
                                let mut st = state.lock().unwrap();
                                if let Some(m) = metrics {
                                    st.metrics = m;
                                }
                                st.recompute()
                            };
                            if !removed.is_empty() || !added.is_empty() {
                                if let Ok(iface_ref) = conn
                                    .object_server()
                                    .interface::<_, StatusNotifierWatcher>("/StatusNotifierWatcher")
                                    .await
                                {
                                    let emitter = iface_ref.signal_emitter();
                                    let iface = iface_ref.get().await;
                                    emit_bar_diff(emitter, &iface, removed, added).await;
                                }
                            }
                        }
                        WatcherEvent::ItemMeta { id, passive, title } => {
                            let (removed, added) = {
                                let mut st = state.lock().unwrap();
                                let mut changed = false;
                                if let Some(it) = st.items.iter_mut().find(|i| i.id == id) {
                                    if it.passive != passive {
                                        it.passive = passive;
                                        changed = true;
                                    }
                                    if !title.is_empty() && it.title != title {
                                        it.title = title;
                                        changed = true;
                                    }
                                }
                                if changed {
                                    st.recompute()
                                } else {
                                    (Vec::new(), Vec::new())
                                }
                            };
                            if !removed.is_empty() || !added.is_empty() {
                                if let Ok(iface_ref) = conn
                                    .object_server()
                                    .interface::<_, StatusNotifierWatcher>("/StatusNotifierWatcher")
                                    .await
                                {
                                    let emitter = iface_ref.signal_emitter();
                                    let iface = iface_ref.get().await;
                                    emit_bar_diff(emitter, &iface, removed, added).await;
                                }
                            }
                        }
                    }
                }
            }
        }
    });
}

// ---------------- Watch & Client Helpers ----------------

fn query_daemon(cmd: &str) -> Option<String> {
    let path = ipc::socket_path(DAEMON_SOCK);
    let mut stream = UnixStream::connect(&path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out)
}

fn run_watch() {
    let empty = r#"{"text":"","tooltip":"","class":"empty"}"#;
    let mut last_sent = String::new();
    let stdout = io::stdout();

    loop {
        let path = ipc::socket_path(DAEMON_SOCK);
        if let Ok(mut stream) = UnixStream::connect(&path) {
            if stream.write_all(b"subscribe").is_ok() {
                let reader = BufReader::new(stream);
                for line in reader.lines() {
                    match line {
                        Ok(l) if !l.trim().is_empty() => {
                            if l != last_sent {
                                let mut out = stdout.lock();
                                if writeln!(out, "{l}").is_err() || out.flush().is_err() {
                                    return;
                                }
                                last_sent = l;
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }
        }
        if last_sent != empty {
            let mut out = stdout.lock();
            if writeln!(out, "{empty}").is_err() || out.flush().is_err() {
                return;
            }
            last_sent = empty.to_string();
        }
        std::thread::sleep(Duration::from_millis(600));
    }
}

// ---------------- Icon Resolution & DBusMenu ----------------

fn gtk_icon_theme() -> Option<String> {
    let p = ipc::home_dir().join(".config/gtk-3.0/settings.ini");
    let raw = fs::read_to_string(p).ok()?;
    for line in raw.lines() {
        if let Some(rest) = line.trim().strip_prefix("gtk-icon-theme-name") {
            if let Some(val) = rest.trim().strip_prefix('=') {
                let v = val.trim().to_string();
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn load_icon_file(path: &Path) -> Option<image::Handle> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "svg" || ext == "svgz" {
        if which("rsvg-convert") {
            let path_s = path.to_str()?;
            let bytes = run_capture_bytes("rsvg-convert", &["-w", "32", "-h", "32", path_s])?;
            if !bytes.is_empty() {
                return Some(image::Handle::from_bytes(bytes));
            }
        }
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(image::Handle::from_bytes(bytes))
}

fn find_icon_in_dir(base: &Path, name: &str) -> Option<PathBuf> {
    for ext in ["png", "svg"] {
        let direct = base.join(format!("{name}.{ext}"));
        if direct.is_file() {
            return Some(direct);
        }
    }
    let sizes = ["32x32", "48x48", "24x24", "22x22", "64x64", "16x16", "scalable", "symbolic"];
    let cats = ["apps", "status", "panel", "devices", "actions", "places", "categories"];
    for sz in sizes {
        for cat in cats {
            for ext in ["png", "svg"] {
                let c = base.join(sz).join(cat).join(format!("{name}.{ext}"));
                if c.is_file() {
                    return Some(c);
                }
                let c2 = base.join(cat).join(sz).join(format!("{name}.{ext}"));
                if c2.is_file() {
                    return Some(c2);
                }
            }
        }
    }
    None
}

fn resolve_icon_name(icon_name: &str, theme_path: &str) -> Option<image::Handle> {
    let name = icon_name.trim();
    if name.is_empty() {
        return None;
    }
    let as_path = Path::new(name);
    if as_path.is_absolute() && as_path.is_file() {
        return load_icon_file(as_path);
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if !theme_path.trim().is_empty() {
        search_dirs.push(PathBuf::from(theme_path.trim()));
    }
    let home = ipc::home_dir();
    if let Some(theme) = gtk_icon_theme() {
        search_dirs.push(home.join(".local/share/icons").join(&theme));
        search_dirs.push(home.join(".icons").join(&theme));
        search_dirs.push(PathBuf::from("/usr/share/icons").join(&theme));
    }
    search_dirs.push(home.join(".local/share/icons/hicolor"));
    search_dirs.push(PathBuf::from("/usr/share/icons/hicolor"));
    search_dirs.push(PathBuf::from("/usr/share/icons/Adwaita"));
    search_dirs.push(PathBuf::from("/usr/share/pixmaps"));

    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        if let Some(found) = find_icon_in_dir(&dir, name) {
            if let Some(h) = load_icon_file(&found) {
                return Some(h);
            }
        }
    }
    None
}

fn pixmap_to_handle(pixmaps: Vec<(i32, i32, Vec<u8>)>) -> Option<image::Handle> {
    let best = pixmaps
        .into_iter()
        .filter(|(w, h, data)| *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4)
        .min_by_key(|(w, h, _)| (*w - 32).abs() + (*h - 32).abs())?;

    let (w, h, argb) = best;
    let mut rgba = Vec::with_capacity(argb.len());
    for px in argb.chunks_exact(4) {
        // SNI IconPixmap is network byte order ARGB32 -> iced expects RGBA
        rgba.push(px[1]);
        rgba.push(px[2]);
        rgba.push(px[3]);
        rgba.push(px[0]);
    }
    Some(image::Handle::from_rgba(w as u32, h as u32, rgba))
}

#[derive(Debug, Clone)]
struct MenuEntry {
    id: i32,
    label: String,
    enabled: bool,
    is_separator: bool,
    checked: Option<bool>,
    depth: u8,
}

fn clean_mnemonic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_dbusmenu_node(node: &ZValue<'_>, depth: u8, out: &mut Vec<MenuEntry>) {
    let Ok(st) = Structure::try_from(node.clone()) else {
        return;
    };
    let fields = st.fields();
    if fields.len() < 3 {
        return;
    }
    let id = i32::try_from(&fields[0]).unwrap_or(-1);
    let props: HashMap<String, ZValue<'_>> =
        HashMap::try_from(fields[1].clone()).unwrap_or_default();

    let visible = props
        .get("visible")
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(true);
    if !visible {
        return;
    }

    let enabled = props
        .get("enabled")
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(true);

    let item_type = props
        .get("type")
        .and_then(|v| <&str>::try_from(v).ok())
        .unwrap_or("standard");

    let label = props
        .get("label")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(clean_mnemonic)
        .unwrap_or_default();

    let toggle_type = props
        .get("toggle-type")
        .and_then(|v| <&str>::try_from(v).ok())
        .unwrap_or("");
    let checked = if toggle_type == "checkmark" || toggle_type == "radio" {
        let state = props
            .get("toggle-state")
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0);
        Some(state == 1)
    } else {
        None
    };

    if depth > 0 {
        if item_type == "separator" {
            out.push(MenuEntry {
                id,
                label: String::new(),
                enabled: false,
                is_separator: true,
                checked: None,
                depth: depth - 1,
            });
            return;
        }
        if !label.trim().is_empty() {
            out.push(MenuEntry {
                id,
                label,
                enabled,
                is_separator: false,
                checked,
                depth: depth - 1,
            });
        }
    }

    if depth < 3 {
        if let Ok(children) = Vec::<ZValue<'_>>::try_from(fields[2].clone()) {
            for child in children {
                let inner = match child {
                    ZValue::Value(v) => *v,
                    other => other,
                };
                parse_dbusmenu_node(&inner, depth + 1, out);
            }
        }
    }
}

#[derive(Debug, Clone)]
struct PopupItem {
    id: String,
    bus_name: String,
    object_path: String,
    title: String,
    subtitle: String,
    icon: Option<image::Handle>,
    menu_path: Option<String>,
    item_is_menu: bool,
    needs_attention: bool,
}

async fn fetch_popup_items_async() -> Vec<PopupItem> {
    let Some(raw) = query_daemon("list") else {
        return Vec::new();
    };
    let refs: Vec<OverflowItemRef> = serde_json::from_str(raw.trim()).unwrap_or_default();
    if refs.is_empty() {
        return Vec::new();
    }
    let Ok(conn) = zbus::Connection::session().await else {
        return Vec::new();
    };

    let mut items = Vec::with_capacity(refs.len());
    for r in refs {
        let mut title = r.title.clone();
        let mut subtitle = String::new();
        let mut icon = None;
        let mut menu_path = None;
        let mut item_is_menu = false;
        let mut needs_attention = false;

        if let Ok(proxy) = zbus::Proxy::new(
            &conn,
            r.bus_name.as_str(),
            r.object_path.as_str(),
            "org.kde.StatusNotifierItem",
        )
        .await
        {
            let status = proxy
                .get_property::<String>("Status")
                .await
                .unwrap_or_default();
            needs_attention = status.eq_ignore_ascii_case("NeedsAttention");

            if let Ok(t) = proxy.get_property::<String>("Title").await {
                if !t.trim().is_empty() {
                    title = t.trim().to_string();
                }
            }
            if let Ok((_ic, _px, tt_title, tt_desc)) = proxy
                .get_property::<(String, Vec<(i32, i32, Vec<u8>)>, String, String)>("ToolTip")
                .await
            {
                if title.is_empty() && !tt_title.trim().is_empty() {
                    title = tt_title.trim().to_string();
                }
                let desc = tt_desc.trim();
                if !desc.is_empty() && desc != title {
                    subtitle = desc.lines().next().unwrap_or("").to_string();
                } else if !tt_title.trim().is_empty() && tt_title.trim() != title {
                    subtitle = tt_title.trim().to_string();
                }
            }
            if title.is_empty() {
                if let Ok(id_prop) = proxy.get_property::<String>("Id").await {
                    title = id_prop.trim().to_string();
                }
            }
            if title.is_empty() {
                title = r.bus_name.clone();
            }

            let theme_path = proxy
                .get_property::<String>("IconThemePath")
                .await
                .unwrap_or_default();

            if needs_attention {
                if let Ok(px) = proxy
                    .get_property::<Vec<(i32, i32, Vec<u8>)>>("AttentionIconPixmap")
                    .await
                {
                    icon = pixmap_to_handle(px);
                }
                if icon.is_none() {
                    if let Ok(nm) = proxy.get_property::<String>("AttentionIconName").await {
                        icon = resolve_icon_name(&nm, &theme_path);
                    }
                }
            }
            if icon.is_none() {
                if let Ok(nm) = proxy.get_property::<String>("IconName").await {
                    icon = resolve_icon_name(&nm, &theme_path);
                }
            }
            if icon.is_none() {
                if let Ok(px) = proxy
                    .get_property::<Vec<(i32, i32, Vec<u8>)>>("IconPixmap")
                    .await
                {
                    icon = pixmap_to_handle(px);
                }
            }

            if let Ok(mp) = proxy.get_property::<OwnedObjectPath>("Menu").await {
                let s = mp.as_str().to_string();
                if !s.is_empty() && s != "/" {
                    menu_path = Some(s);
                }
            }
            item_is_menu = proxy.get_property::<bool>("ItemIsMenu").await.unwrap_or(false);
        }

        items.push(PopupItem {
            id: r.id,
            bus_name: r.bus_name,
            object_path: r.object_path,
            title,
            subtitle,
            icon,
            menu_path,
            item_is_menu,
            needs_attention,
        });
    }
    items
}

async fn fetch_item_menu_async(bus_name: String, menu_path: String) -> Vec<MenuEntry> {
    let Ok(conn) = zbus::Connection::session().await else {
        return Vec::new();
    };
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        bus_name.as_str(),
        menu_path.as_str(),
        "com.canonical.dbusmenu",
    )
    .await
    else {
        return Vec::new();
    };
    let _ = tokio::time::timeout(
        Duration::from_millis(250),
        proxy.call::<_, _, bool>("AboutToShow", &(0i32,)),
    )
    .await;

    let res = tokio::time::timeout(
        Duration::from_millis(600),
        proxy.call::<_, _, (u32, OwnedValue)>("GetLayout", &(0i32, -1i32, Vec::<String>::new())),
    )
    .await;

    let Ok(Ok((_rev, root))) = res else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    let root_val: ZValue<'_> = root.into();
    parse_dbusmenu_node(&root_val, 0, &mut entries);
    entries
}

async fn activate_sni_async(bus_name: String, object_path: String, secondary: bool) {
    let Ok(conn) = zbus::Connection::session().await else {
        return;
    };
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        bus_name.as_str(),
        object_path.as_str(),
        "org.kde.StatusNotifierItem",
    )
    .await
    else {
        return;
    };
    let method = if secondary {
        "SecondaryActivate"
    } else {
        "Activate"
    };
    let _ = proxy.call_noreply(method, &(0i32, 0i32)).await;
}

async fn click_menu_item_async(bus_name: String, menu_path: String, item_id: i32) {
    let Ok(conn) = zbus::Connection::session().await else {
        return;
    };
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        bus_name.as_str(),
        menu_path.as_str(),
        "com.canonical.dbusmenu",
    )
    .await
    else {
        return;
    };
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let _ = proxy
        .call_noreply("Event", &(item_id, "clicked", ZValue::I32(0), ts))
        .await;
}

// ---------------- Iced Overflow Dropdown Popup ----------------

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Refresh,
    Loaded(Vec<PopupItem>),
    Activate(String, String, bool),
    ToggleMenu(String, String, String),
    MenuLoaded(String, Vec<MenuEntry>),
    ClickMenu(String, String, i32),
    ActionDone,
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct OverflowPopup {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    loaded_once: bool,
    items: Vec<PopupItem>,
    expanded_id: Option<String>,
    expanded_menu: Vec<MenuEntry>,
    menu_loading: bool,
}

impl OverflowPopup {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self {
            opened_at: Instant::now(),
            has_focused: false,
            cursor_inside: false,
            loaded_once: false,
            items: Vec::new(),
            expanded_id: None,
            expanded_menu: Vec::new(),
            menu_loading: false,
        };
        let task = update(&mut app, Message::Refresh);
        (app, task)
    }
}

fn update(state: &mut OverflowPopup, message: Message) -> Task<Message> {
    match message {
        Message::Refresh => Task::perform(fetch_popup_items_async(), Message::Loaded),
        Message::Loaded(items) => {
            if items.is_empty() && state.loaded_once {
                return iced::exit();
            }
            state.loaded_once = true;
            if let Some(ref exp) = state.expanded_id {
                if !items.iter().any(|i| &i.id == exp) {
                    state.expanded_id = None;
                    state.expanded_menu.clear();
                }
            }
            state.items = items;
            Task::none()
        }
        Message::Activate(bus, path, secondary) => Task::perform(
            async move {
                activate_sni_async(bus, path, secondary).await;
            },
            |_| Message::ActionDone,
        ),
        Message::ToggleMenu(id, bus, menu_path) => {
            if state.expanded_id.as_deref() == Some(id.as_str()) {
                state.expanded_id = None;
                state.expanded_menu.clear();
                state.menu_loading = false;
                Task::none()
            } else {
                state.expanded_id = Some(id.clone());
                state.expanded_menu.clear();
                state.menu_loading = true;
                Task::perform(
                    async move {
                        let entries = fetch_item_menu_async(bus, menu_path).await;
                        (id, entries)
                    },
                    |(id, entries)| Message::MenuLoaded(id, entries),
                )
            }
        }
        Message::MenuLoaded(id, entries) => {
            if state.expanded_id.as_deref() == Some(id.as_str()) {
                state.menu_loading = false;
                state.expanded_menu = entries;
            }
            Task::none()
        }
        Message::ClickMenu(bus, menu_path, item_id) => Task::perform(
            async move {
                click_menu_item_async(bus, menu_path, item_id).await;
            },
            |_| Message::ActionDone,
        ),
        Message::ActionDone => iced::exit(),
        Message::Close => iced::exit(),
        Message::Ipc(cmd) => {
            if matches!(cmd.as_str(), "toggle" | "close" | "quit") {
                iced::exit()
            } else {
                Task::none()
            }
        }
        Message::Event(ev) => match ev {
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => iced::exit(),
            Event::Mouse(iced::mouse::Event::CursorEntered) => {
                state.cursor_inside = true;
                Task::none()
            }
            Event::Mouse(iced::mouse::Event::CursorLeft) => {
                state.cursor_inside = false;
                Task::none()
            }
            Event::Window(iced::window::Event::Focused) => {
                state.has_focused = true;
                Task::none()
            }
            Event::Window(iced::window::Event::Unfocused) => {
                if state.has_focused
                    && !state.cursor_inside
                    && state.opened_at.elapsed() > Duration::from_millis(350)
                {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        },
        _ => Task::none(),
    }
}

fn view(state: &OverflowPopup) -> Element<'_, Message> {
    let header = row![
        text(format!("󰅀  HIDDEN TRAY ({})", state.items.len()))
            .size(10)
            .color(theme::TEXT_MUTED)
            .width(Length::Fill),
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([3, 8])
            .on_press(Message::Close),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut list = column![].spacing(6);

    if state.items.is_empty() {
        list = list.push(
            container(
                text(if state.loaded_once {
                    "No hidden tray icons"
                } else {
                    "Loading..."
                })
                .size(11)
                .color(theme::TEXT_MUTED),
            )
            .padding([16, 0])
            .center_x(Length::Fill),
        );
    } else {
        for item in &state.items {
            let icon_el: Element<'_, Message> = if let Some(handle) = &item.icon {
                image(handle.clone())
                    .width(20)
                    .height(20)
                    .content_fit(ContentFit::Contain)
                    .into()
            } else {
                container(text("󰀻").size(14).color(theme::TEXT_LIGHT))
                    .width(20)
                    .height(20)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into()
            };

            let mut label_col = column![text(&item.title)
                .size(12)
                .color(if item.needs_attention {
                    theme::YELLOW
                } else {
                    theme::TEXT_WHITE
                })]
            .spacing(1)
            .width(Length::Fill);

            if !item.subtitle.is_empty() {
                label_col = label_col.push(
                    text(&item.subtitle)
                        .size(10)
                        .color(theme::TEXT_MUTED),
                );
            }

            let left_msg = if item.item_is_menu {
                if let Some(mp) = &item.menu_path {
                    Message::ToggleMenu(item.id.clone(), item.bus_name.clone(), mp.clone())
                } else {
                    Message::Activate(item.bus_name.clone(), item.object_path.clone(), false)
                }
            } else {
                Message::Activate(item.bus_name.clone(), item.object_path.clone(), false)
            };

            let right_msg = if let Some(mp) = &item.menu_path {
                Message::ToggleMenu(item.id.clone(), item.bus_name.clone(), mp.clone())
            } else {
                Message::Noop
            };

            let mid_msg =
                Message::Activate(item.bus_name.clone(), item.object_path.clone(), true);

            let clickable_main = mouse_area(
                row![icon_el, label_col]
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
            )
            .on_press(left_msg)
            .on_right_press(right_msg)
            .on_middle_press(mid_msg);

            let mut item_row = row![clickable_main]
                .spacing(6)
                .align_y(Alignment::Center);

            if let Some(mp) = &item.menu_path {
                let is_open = state.expanded_id.as_deref() == Some(item.id.as_str());
                item_row = item_row.push(
                    button(text(if is_open { "󰅃" } else { "󰇙" }).size(11))
                        .style(if is_open {
                            theme::primary_btn
                        } else {
                            theme::action_btn
                        })
                        .padding([4, 8])
                        .on_press(Message::ToggleMenu(
                            item.id.clone(),
                            item.bus_name.clone(),
                            mp.clone(),
                        )),
                );
            }

            let mut card_col = column![item_row].spacing(6);

            if state.expanded_id.as_deref() == Some(item.id.as_str()) {
                if let Some(mp) = &item.menu_path {
                    let sep = container(Space::new().height(1))
                        .width(Length::Fill)
                        .style(|_| container::Style {
                            background: Some(theme::BORDER_BTN.into()),
                            ..Default::default()
                        });
                    card_col = card_col.push(sep);

                    if state.menu_loading {
                        card_col = card_col.push(
                            text("Loading menu...").size(10).color(theme::TEXT_MUTED),
                        );
                    } else if state.expanded_menu.is_empty() {
                        card_col = card_col.push(
                            text("No menu entries").size(10).color(theme::TEXT_MUTED),
                        );
                    } else {
                        let mut mcol = column![].spacing(3);
                        for entry in &state.expanded_menu {
                            if entry.is_separator {
                                mcol = mcol.push(
                                    container(Space::new().height(1))
                                        .width(Length::Fill)
                                        .style(|_| container::Style {
                                            background: Some(theme::BORDER_DIM.into()),
                                            ..Default::default()
                                        }),
                                );
                                continue;
                            }
                            let prefix = match entry.checked {
                                Some(true) => "✓ ",
                                Some(false) => "○ ",
                                None => "",
                            };
                            let indent = "  ".repeat(entry.depth as usize);
                            let lbl = format!("{indent}{prefix}{}", entry.label);
                            let mut btn = button(
                                text(lbl).size(11).color(if entry.enabled {
                                    theme::TEXT_LIGHT
                                } else {
                                    theme::TEXT_DIM
                                }),
                            )
                            .width(Length::Fill)
                            .padding([4, 8])
                            .style(theme::action_btn);
                            if entry.enabled {
                                btn = btn.on_press(Message::ClickMenu(
                                    item.bus_name.clone(),
                                    mp.clone(),
                                    entry.id,
                                ));
                            }
                            mcol = mcol.push(btn);
                        }
                        card_col = card_col.push(mcol);
                    }
                }
            }

            list = list.push(
                container(card_col)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .style(theme::card_style),
            );
        }
    }

    let menu_extra = if state.expanded_id.is_some() {
        (state.expanded_menu.len().max(2) as f32) * 26.0 + 18.0
    } else {
        0.0
    };
    let est_h = (56.0 + (state.items.len().max(1) as f32) * 52.0 + menu_extra).clamp(112.0, 480.0);

    let panel = container(
        column![header, scrollable(list).height(Length::Fill)].spacing(8),
    )
    .padding(12)
    .width(Length::Fixed(316.0))
    .height(Length::Fixed(est_h))
    .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        36.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &OverflowPopup) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_millis(1500)).map(|_| Message::Refresh),
        ipc::spawn_ipc_listener(POPUP_SOCK).map(Message::Ipc),
        iced::event::listen().map(Message::Event),
    ])
}

fn run_popup() {
    if ipc::try_send_to_existing(POPUP_SOCK, "toggle") {
        return;
    }
    ipc::close_other_popups(POPUP_SOCK);
    let _guard = SocketGuard::new(POPUP_SOCK);
    iced_layershell::disable_clipboard();

    let layer_settings = LayerShellSettings {
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Top,
        exclusive_zone: 0,
        size: None,
        margin: (0, 0, 0, 0),
        keyboard_interactivity: KeyboardInteractivity::OnDemand,
        ..Default::default()
    };

    let _ = iced_layershell::application(
        OverflowPopup::boot,
        "waybar-tray-overflow",
        update,
        view,
    )
    .layer_settings(layer_settings)
    .default_font(theme::FONT_UI)
    .theme(|_: &OverflowPopup| theme::app_theme())
    .style(|_: &OverflowPopup, t: &iced::Theme| theme::transparent_style(t))
    .scale_factor(|_: &OverflowPopup| 1.15)
    .subscription(subscription)
    .run();
}

pub fn run(args: &[String]) {
    match args.first().map(String::as_str) {
        Some("--watch") | Some("watch") => run_watch(),
        Some("--status") | Some("status") => {
            if let Some(s) = query_daemon("status") {
                print!("{s}");
            } else {
                println!(r#"{{"text":"","tooltip":"","class":"empty"}}"#);
            }
        }
        Some("--debug") | Some("debug") => {
            if let Some(s) = query_daemon("debug") {
                print!("{s}");
            } else {
                eprintln!("tray-daemon is not running");
                std::process::exit(1);
            }
        }
        Some("--recalc") | Some("recalc") => {
            if let Some(s) = query_daemon("recalc") {
                print!("{s}");
            }
        }
        _ => run_popup(),
    }
}
