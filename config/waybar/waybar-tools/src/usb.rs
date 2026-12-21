use crate::cmd::{run_bg, run_capture, spawn_detached};
use crate::ipc::{self, SocketGuard};
use crate::theme;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const SOCK_NAME: &str = "usb_popup";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPartition {
    pub name: String,
    pub path: String,
    pub label: String,
    pub fstype: String,
    pub size: u64,
    pub mountpoint: Option<String>,
    pub is_crypt: bool,
    pub backing_luks: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDrive {
    pub name: String,
    pub path: String,
    pub display_name: String,
    pub vendor_model: String,
    pub tran: String,
    pub size: u64,
    pub partitions: Vec<UsbPartition>,
}

impl UsbDrive {
    fn is_mounted(&self) -> bool {
        self.partitions.iter().any(|p| p.mountpoint.is_some())
    }
}

#[derive(Serialize)]
struct WaybarOut {
    text: String,
    tooltip: String,
    class: String,
}

fn val_bool(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "TRUE"),
        _ => false,
    }
}

fn val_u64(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn val_str(v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn first_mountpoint(node: &Value) -> Option<String> {
    if let Some(arr) = node.get("mountpoints").and_then(Value::as_array) {
        for item in arr {
            if let Some(mp) = item.as_str() {
                let mp = mp.trim();
                if !mp.is_empty() && mp != "[SWAP]" {
                    return Some(mp.to_string());
                }
            }
        }
    }
    if let Some(mp) = node.get("mountpoint").and_then(Value::as_str) {
        let mp = mp.trim();
        if !mp.is_empty() && mp != "[SWAP]" {
            return Some(mp.to_string());
        }
    }
    None
}

fn collect_partitions(node: &Value, parent_luks: Option<&str>, out: &mut Vec<UsbPartition>) {
    let children = node.get("children").and_then(Value::as_array);
    let dev_type = val_str(node.get("type"));
    let path = val_str(node.get("path"));
    let name = val_str(node.get("name"));
    let label = val_str(node.get("label"));
    let fstype = val_str(node.get("fstype"));
    let size = val_u64(node.get("size"));
    let mp = first_mountpoint(node);

    let has_children = children.map(|c| !c.is_empty()).unwrap_or(false);

    if has_children {
        let next_luks = if fstype == "crypto_LUKS" && !path.is_empty() {
            Some(path.as_str())
        } else {
            parent_luks
        };
        if let Some(kids) = children {
            for kid in kids {
                collect_partitions(kid, next_luks, out);
            }
        }
    }

    // Include partition/crypt leaves, or a whole-disk filesystem (e.g. ISO/superfloppy) with no children
    let is_leaf_fs = if dev_type == "disk" {
        !has_children && (!fstype.is_empty() || mp.is_some())
    } else {
        !has_children || mp.is_some()
    };

    if is_leaf_fs && !path.is_empty() && fstype != "swap" {
        // Skip raw crypto_LUKS container if it already has an unlocked child in `out`
        if fstype == "crypto_LUKS" && has_children {
            return;
        }
        out.push(UsbPartition {
            name,
            path,
            label,
            fstype,
            size,
            mountpoint: mp,
            is_crypt: dev_type == "crypt",
            backing_luks: if dev_type == "crypt" {
                parent_luks.map(str::to_string)
            } else {
                None
            },
        });
    }
}

fn is_efi_like_label(label: &str) -> bool {
    let upper = label.to_ascii_uppercase();
    upper == "EFI" || upper.contains("VTOYEFI") || upper == "ESP"
}

fn pick_display_name(vendor_model: &str, dev_name: &str, parts: &[UsbPartition]) -> String {
    // Prefer a mounted non-EFI partition label
    if let Some(p) = parts
        .iter()
        .find(|p| p.mountpoint.is_some() && !p.label.is_empty() && !is_efi_like_label(&p.label))
    {
        return p.label.clone();
    }
    // Next, any non-EFI partition label
    if let Some(p) = parts
        .iter()
        .find(|p| !p.label.is_empty() && !is_efi_like_label(&p.label))
    {
        return p.label.clone();
    }
    // Next, any partition label
    if let Some(p) = parts.iter().find(|p| !p.label.is_empty()) {
        return p.label.clone();
    }
    if !vendor_model.is_empty() {
        return vendor_model.to_string();
    }
    dev_name.to_string()
}

pub fn list_removable_drives() -> Vec<UsbDrive> {
    let res = run_capture(
        "lsblk",
        &[
            "-J",
            "-b",
            "-o",
            "NAME,PATH,TYPE,TRAN,RM,HOTPLUG,MODEL,VENDOR,SIZE,LABEL,FSTYPE,MOUNTPOINTS",
        ],
    );
    if !res.success || res.stdout.trim().is_empty() {
        return Vec::new();
    }

    let Ok(json) = serde_json::from_str::<Value>(&res.stdout) else {
        return Vec::new();
    };
    let Some(devs) = json.get("blockdevices").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut drives = Vec::new();
    for dev in devs {
        let dev_type = val_str(dev.get("type"));
        if dev_type != "disk" {
            continue;
        }
        let size = val_u64(dev.get("size"));
        if size == 0 {
            continue;
        }
        let tran = val_str(dev.get("tran")).to_ascii_lowercase();
        let rm = val_bool(dev.get("rm"));
        let hotplug = val_bool(dev.get("hotplug"));

        // Include USB disks (flash drives & external USB SSDs/HDDs) and hotplug removable disks (e.g. SD cards)
        if tran != "usb" && !(rm && hotplug) {
            continue;
        }

        let name = val_str(dev.get("name"));
        let path = val_str(dev.get("path"));
        if path.is_empty() {
            continue;
        }

        let vendor = val_str(dev.get("vendor"));
        let model = val_str(dev.get("model"));
        let vendor_model = match (vendor.is_empty(), model.is_empty()) {
            (false, false) => {
                if model.to_ascii_lowercase().starts_with(&vendor.to_ascii_lowercase()) {
                    model
                } else {
                    format!("{vendor} {model}")
                }
            }
            (false, true) => vendor,
            (true, false) => model,
            (true, true) => String::new(),
        };

        let mut partitions = Vec::new();
        collect_partitions(dev, None, &mut partitions);

        let display_name = pick_display_name(&vendor_model, &name, &partitions);

        drives.push(UsbDrive {
            name,
            path,
            display_name,
            vendor_model,
            tran,
            size,
            partitions,
        });
    }

    drives
}

fn format_size(bytes: u64) -> String {
    const TB: f64 = 1_000_000_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    const MB: f64 = 1_000_000.0;
    const KB: f64 = 1_000.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn notify(title: &str, body: &str, urgent: bool) {
    let urgency = if urgent { "critical" } else { "normal" };
    spawn_detached(
        "notify-send",
        &[
            "-a",
            "USB Storage",
            "-u",
            urgency,
            "-i",
            "drive-removable-media",
            title,
            body,
        ],
    );
}

fn clean_udisks_error(stderr: &str) -> String {
    let s = stderr.trim();
    if s.contains("target is busy") || s.contains("DeviceOrResourceBusy") {
        return "Device is busy — close apps/terminals using it".to_string();
    }
    s.lines()
        .last()
        .unwrap_or("Operation failed")
        .trim()
        .to_string()
}

fn eject_drive_blocking(drive: UsbDrive) -> Result<String, String> {
    // Unmount crypt children before regular partitions
    let mut parts_sorted = drive.partitions.clone();
    parts_sorted.sort_by_key(|p| if p.is_crypt { 0 } else { 1 });

    for part in &parts_sorted {
        if part.mountpoint.is_some() {
            let res = run_capture("udisksctl", &["unmount", "-b", &part.path]);
            if !res.success {
                let err = clean_udisks_error(&res.stderr);
                let msg = format!("Failed to unmount {}: {err}", part.path);
                notify("USB Eject Failed", &msg, true);
                return Err(msg);
            }
        }
        if part.is_crypt {
            if let Some(ref backing) = part.backing_luks {
                let _ = run_capture("udisksctl", &["lock", "-b", backing]);
            }
        }
    }

    let _ = run_capture("sync", &[]);

    let res = run_capture("udisksctl", &["power-off", "-b", &drive.path]);
    if res.success {
        let msg = format!("{} is safe to remove", drive.display_name);
        notify("USB Ejected", &msg, false);
        Ok(msg)
    } else {
        let err_raw = res.stderr.to_ascii_lowercase();
        if err_raw.contains("not supported") || err_raw.contains("canpoweroff") {
            let msg = format!("{} unmounted (safe to remove)", drive.display_name);
            notify("USB Unmounted", &msg, false);
            Ok(msg)
        } else {
            let err = clean_udisks_error(&res.stderr);
            let msg = format!("Failed to power off {}: {err}", drive.display_name);
            notify("USB Eject Failed", &msg, true);
            Err(msg)
        }
    }
}

fn mount_partition_blocking(part_path: String) -> Result<String, String> {
    let res = run_capture("udisksctl", &["mount", "-b", &part_path]);
    if res.success {
        let out = res.stdout.trim();
        let msg = if out.is_empty() {
            format!("Mounted {part_path}")
        } else {
            out.to_string()
        };
        Ok(msg)
    } else {
        Err(clean_udisks_error(&res.stderr))
    }
}

fn build_waybar_payload(drives: &[UsbDrive]) -> WaybarOut {
    if drives.is_empty() {
        return WaybarOut {
            text: String::new(),
            tooltip: String::new(),
            class: "empty".to_string(),
        };
    }

    let any_mounted = drives.iter().any(UsbDrive::is_mounted);
    let text = if drives.len() == 1 {
        format!("󱊟  {}", truncate_str(&drives[0].display_name, 14))
    } else {
        format!("󱊟  {} USB", drives.len())
    };

    let mut lines = Vec::new();
    for d in drives {
        lines.push(format!(
            "󱊟 {} ({}) [{}]",
            d.display_name,
            format_size(d.size),
            d.path
        ));
        for p in &d.partitions {
            let pname = if p.label.is_empty() {
                p.name.as_str()
            } else {
                p.label.as_str()
            };
            if let Some(ref mp) = p.mountpoint {
                lines.push(format!("  ● {pname} → {mp}"));
            } else if !p.fstype.is_empty() {
                lines.push(format!("  ○ {pname} ({}, unmounted)", p.fstype));
            }
        }
    }
    lines.push(String::new());
    lines.push("Left-click: Manage & Eject".to_string());
    lines.push("Right-click: Eject All".to_string());

    WaybarOut {
        text,
        tooltip: lines.join("\n"),
        class: if any_mounted {
            "mounted".to_string()
        } else {
            "unmounted".to_string()
        },
    }
}

fn emit_json(payload: &WaybarOut) -> bool {
    let Ok(json) = serde_json::to_string(payload) else {
        return true;
    };
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{json}").is_ok() && stdout.flush().is_ok()
}

fn run_watch() {
    let (tx, rx) = mpsc::channel::<()>();

    // Event-driven block device monitor via udevadm (0% CPU when idle)
    thread::spawn(move || loop {
        let child = Command::new("udevadm")
            .args(["monitor", "--udev", "--subsystem-match=block"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();

        match child {
            Ok(mut c) => {
                if let Some(stdout) = c.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if line.starts_with("UDEV") {
                            let _ = tx.send(());
                        }
                    }
                }
                let _ = c.wait();
            }
            Err(_) => {
                thread::sleep(Duration::from_secs(5));
            }
        }
        thread::sleep(Duration::from_secs(1));
    });

    let mut last_json = String::new();
    let mut last_mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut has_drives = false;
    let mut pending_recheck: Option<Instant> = None;

    let mut refresh = |last_json: &mut String, has_drives: &mut bool| -> bool {
        let drives = list_removable_drives();
        *has_drives = !drives.is_empty();
        let payload = build_waybar_payload(&drives);
        if let Ok(json) = serde_json::to_string(&payload) {
            if json != *last_json {
                *last_json = json;
                return emit_json(&payload);
            }
        }
        true
    };

    if !refresh(&mut last_json, &mut has_drives) {
        return;
    }

    loop {
        let timeout = if let Some(at) = pending_recheck {
            at.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(500))
        } else if has_drives {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(30)
        };

        match rx.recv_timeout(timeout) {
            Ok(()) => {
                // Drain burst of udev events for a single plug/unplug
                thread::sleep(Duration::from_millis(220));
                while rx.try_recv().is_ok() {}
                last_mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
                if !refresh(&mut last_json, &mut has_drives) {
                    return;
                }
                // Schedule one delayed check to catch udisks automounting right after plug-in
                pending_recheck = Some(Instant::now() + Duration::from_millis(900));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut should_refresh = false;
                if let Some(at) = pending_recheck {
                    if Instant::now() >= at {
                        pending_recheck = None;
                        should_refresh = true;
                    }
                }
                if has_drives {
                    let cur_mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
                    if cur_mounts != last_mounts {
                        last_mounts = cur_mounts;
                        should_refresh = true;
                    }
                } else if !should_refresh {
                    // Occasional safety fallback check every 30s
                    should_refresh = true;
                }
                if should_refresh && !refresh(&mut last_json, &mut has_drives) {
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn run_eject_all() {
    let drives = list_removable_drives();
    if drives.is_empty() {
        notify("USB Storage", "No removable drives connected", false);
        return;
    }
    for drive in drives {
        let _ = eject_drive_blocking(drive);
    }
}

// ============================================================================
// Iced Layer-Shell Popup
// ============================================================================

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Refresh,
    EjectDrive(String),
    EjectAll,
    EjectFinished(Result<String, String>),
    MountPart(String),
    MountFinished(Result<String, String>),
    OpenPath(String),
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct UsbPopupState {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    drives: Vec<UsbDrive>,
    busy_drive: Option<String>,
    status_msg: Option<(String, bool)>, // (message, is_error)
}

impl UsbPopupState {
    fn new() -> Self {
        Self {
            opened_at: Instant::now(),
            has_focused: false,
            cursor_inside: false,
            drives: list_removable_drives(),
            busy_drive: None,
            status_msg: None,
        }
    }
}

fn update(state: &mut UsbPopupState, message: Message) -> Task<Message> {
    match message {
        Message::Refresh => {
            if state.busy_drive.is_none() {
                state.drives = list_removable_drives();
            }
            Task::none()
        }
        Message::EjectDrive(path) => {
            if state.busy_drive.is_some() {
                return Task::none();
            }
            let Some(drive) = state.drives.iter().find(|d| d.path == path).cloned() else {
                return Task::none();
            };
            state.busy_drive = Some(path);
            state.status_msg = Some((format!("Flushing & ejecting {}…", drive.display_name), false));
            Task::perform(
                run_bg(move || eject_drive_blocking(drive)),
                Message::EjectFinished,
            )
        }
        Message::EjectAll => {
            if state.busy_drive.is_some() || state.drives.is_empty() {
                return Task::none();
            }
            let drives = state.drives.clone();
            state.busy_drive = Some("__all__".to_string());
            state.status_msg = Some(("Ejecting all removable drives…".to_string(), false));
            Task::perform(
                run_bg(move || {
                    let mut errs = Vec::new();
                    for d in drives {
                        if let Err(e) = eject_drive_blocking(d) {
                            errs.push(e);
                        }
                    }
                    if errs.is_empty() {
                        Ok("All drives ejected safely".to_string())
                    } else {
                        Err(errs.join("\n"))
                    }
                }),
                Message::EjectFinished,
            )
        }
        Message::EjectFinished(res) => {
            state.busy_drive = None;
            state.drives = list_removable_drives();
            match res {
                Ok(msg) => {
                    if state.drives.is_empty() {
                        return iced::exit();
                    }
                    state.status_msg = Some((msg, false));
                }
                Err(err) => {
                    state.status_msg = Some((err, true));
                }
            }
            Task::none()
        }
        Message::MountPart(part_path) => {
            if state.busy_drive.is_some() {
                return Task::none();
            }
            state.busy_drive = Some(part_path.clone());
            state.status_msg = Some((format!("Mounting {part_path}…"), false));
            Task::perform(
                run_bg(move || mount_partition_blocking(part_path)),
                Message::MountFinished,
            )
        }
        Message::MountFinished(res) => {
            state.busy_drive = None;
            state.drives = list_removable_drives();
            match res {
                Ok(msg) => state.status_msg = Some((msg, false)),
                Err(err) => state.status_msg = Some((err, true)),
            }
            Task::none()
        }
        Message::OpenPath(mp) => {
            spawn_detached("thunar", &[&mp]);
            iced::exit()
        }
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
                    && state.busy_drive.is_none()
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

fn view(state: &UsbPopupState) -> Element<'_, Message> {
    let top_row = row![
        text("󱊟  REMOVABLE DRIVES")
            .size(10)
            .color(theme::TEXT_MUTED)
            .width(Length::Fill),
        button(text("󰑐").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::Refresh),
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([4, 10])
            .on_press(Message::Close),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut content = column![top_row].spacing(10);

    if let Some((ref msg, is_err)) = state.status_msg {
        let color = if is_err { theme::RED } else { theme::GREEN };
        let banner = container(text(msg.as_str()).size(11).color(color))
            .padding([6, 10])
            .width(Length::Fill)
            .style(theme::card_alt_style);
        content = content.push(banner);
    }

    if state.drives.is_empty() {
        let empty = container(
            column![
                text("No removable drives connected")
                    .size(12)
                    .color(theme::TEXT_MUTED),
                text("Plug in a USB drive or SD card to manage & safely eject it here.")
                    .size(10)
                    .color(theme::TEXT_SUB),
            ]
            .spacing(4),
        )
        .padding([16, 12])
        .width(Length::Fill)
        .style(theme::card_style);
        content = content.push(empty);
    } else {
        let mut list = column![].spacing(8);

        for d in &state.drives {
            let is_busy = state.busy_drive.as_deref() == Some(d.path.as_str())
                || state.busy_drive.as_deref() == Some("__all__");
            let any_busy = state.busy_drive.is_some();

            let eject_label = if is_busy { "Ejecting…" } else { "󰀦  Eject" };
            let mut eject_btn = button(text(eject_label).size(11))
                .style(theme::danger_btn)
                .padding([4, 10]);
            if !any_busy {
                eject_btn = eject_btn.on_press(Message::EjectDrive(d.path.clone()));
            }

            let sub_info = if d.vendor_model.is_empty() {
                format!("{} • {}", d.path, format_size(d.size))
            } else {
                format!("{} • {} • {}", d.path, format_size(d.size), d.vendor_model)
            };

            let mut card_col = column![
                row![
                    column![
                        text(truncate_str(&d.display_name, 24))
                            .size(12)
                            .color(theme::TEXT_WHITE),
                        text(truncate_str(&sub_info, 38))
                            .size(10)
                            .font(theme::FONT_MONO)
                            .color(theme::TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    eject_btn,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(6);

            for p in &d.partitions {
                let p_title = if p.label.is_empty() {
                    p.name.clone()
                } else {
                    p.label.clone()
                };
                let fs_meta = if p.fstype.is_empty() {
                    format_size(p.size)
                } else {
                    format!("{} · {}", p.fstype, format_size(p.size))
                };

                let mut p_row = row![].spacing(6).align_y(Alignment::Center);

                if let Some(ref mp) = p.mountpoint {
                    p_row = p_row.push(
                        column![
                            text(format!("● {} ({})", truncate_str(&p_title, 18), fs_meta))
                                .size(11)
                                .color(theme::GREEN),
                            text(truncate_str(mp, 34))
                                .size(10)
                                .font(theme::FONT_MONO)
                                .color(theme::TEXT_SUB),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                    );
                    let mut open_btn = button(text("󰝰  Open").size(10))
                        .style(theme::action_btn)
                        .padding([3, 8]);
                    if !any_busy {
                        open_btn = open_btn.on_press(Message::OpenPath(mp.clone()));
                    }
                    p_row = p_row.push(open_btn);
                } else {
                    p_row = p_row.push(
                        text(format!("○ {} ({})", truncate_str(&p_title, 20), fs_meta))
                            .size(11)
                            .color(theme::TEXT_MUTED)
                            .width(Length::Fill),
                    );
                    if !p.fstype.is_empty() && p.fstype != "crypto_LUKS" {
                        let mut mount_btn = button(text("Mount").size(10))
                            .style(theme::action_btn)
                            .padding([3, 8]);
                        if !any_busy {
                            mount_btn = mount_btn.on_press(Message::MountPart(p.path.clone()));
                        }
                        p_row = p_row.push(mount_btn);
                    }
                }

                card_col = card_col.push(
                    container(p_row)
                        .padding([5, 8])
                        .width(Length::Fill)
                        .style(theme::card_alt_style),
                );
            }

            let card = container(card_col)
                .padding([10, 12])
                .width(Length::Fill)
                .style(if d.is_mounted() {
                    theme::card_connected_style
                } else {
                    theme::card_style
                });

            list = list.push(card);
        }

        content = content.push(scrollable(list).height(Length::Fill));

        if state.drives.len() > 1 {
            let mut eject_all_btn = button(
                container(text("󰀦  Eject All Drives").size(11)).center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding([6, 10])
            .style(theme::danger_btn);
            if state.busy_drive.is_none() {
                eject_all_btn = eject_all_btn.on_press(Message::EjectAll);
            }
            content = content.push(eject_all_btn);
        }
    }

    let part_count: usize = state.drives.iter().map(|d| d.partitions.len()).sum();
    let est_h = if state.drives.is_empty() {
        150.0
    } else {
        let base = 68.0
            + (state.drives.len() as f32) * 76.0
            + (part_count as f32) * 44.0
            + if state.drives.len() > 1 { 42.0 } else { 0.0 }
            + if state.status_msg.is_some() { 38.0 } else { 0.0 };
        base.clamp(160.0, 500.0)
    };

    let panel = container(content)
        .padding(12)
        .width(Length::Fixed(376.0))
        .height(Length::Fixed(est_h))
        .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        48.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &UsbPopupState) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_secs(2)).map(|_| Message::Refresh),
        ipc::spawn_ipc_listener(SOCK_NAME).map(Message::Ipc),
        iced::event::listen().map(Message::Event),
    ])
}

fn run_popup() {
    if ipc::try_send_to_existing(SOCK_NAME, "toggle") {
        return;
    }
    ipc::close_other_popups(SOCK_NAME);
    let _guard = SocketGuard::new(SOCK_NAME);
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

    let _ = iced_layershell::application(UsbPopupState::new, "waybar-usb", update, view)
        .layer_settings(layer_settings)
        .default_font(theme::FONT_UI)
        .theme(|_: &UsbPopupState| theme::app_theme())
        .style(|_: &UsbPopupState, t: &iced::Theme| theme::transparent_style(t))
        .scale_factor(|_: &UsbPopupState| 1.15)
        .subscription(subscription)
        .run();
}

pub fn run(args: &[String]) {
    match args.first().map(String::as_str) {
        Some("--watch") | Some("watch") => run_watch(),
        Some("--eject-all") | Some("eject-all") => run_eject_all(),
        Some("--status") | Some("status") => {
            let drives = list_removable_drives();
            let payload = build_waybar_payload(&drives);
            let _ = emit_json(&payload);
        }
        _ => run_popup(),
    }
}
