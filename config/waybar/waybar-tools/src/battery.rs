use crate::cmd::{run_bg, run_capture, spawn_detached};
use crate::ipc::{self, SocketGuard};
use crate::theme;
use iced::widget::{button, column, container, progress_bar, row, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SOCK_NAME: &str = "battery_popup";
const BAT_DIR: &str = "/sys/class/power_supply/BAT0";
const AC_DIR: &str = "/sys/class/power_supply/AC0";

fn has_lid() -> bool {
    Path::new("/proc/acpi/button/lid").exists()
}

fn lid_state_path() -> PathBuf {
    ipc::home_dir().join(".config/waybar/lid_action.json")
}

fn load_lid_action() -> String {
    if let Ok(raw) = fs::read_to_string(lid_state_path()) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(a) = v.get("action").and_then(Value::as_str) {
                if matches!(a, "suspend" | "lock" | "ignore" | "poweroff") {
                    return a.to_string();
                }
            }
        }
    }
    "suspend".to_string()
}

fn save_lid_action(action: &str) {
    let p = lid_state_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(p, format!("{{\"action\": \"{action}\"}}"));
}

pub fn run_lid_trigger() {
    match load_lid_action().as_str() {
        "suspend" => spawn_detached("systemctl", &["suspend"]),
        "lock" => spawn_detached("swaylock", &["-f"]),
        "poweroff" => spawn_detached("systemctl", &["poweroff"]),
        "ignore" | _ => {}
    }
}

#[derive(Debug, Clone)]
struct BatteryData {
    capacity: u32,
    status: String,
    state_text: String,
    sub_text: String,
    health_pct: f32,
    wear_pct: f32,
    cycles: String,
    design_wh: String,
    voltage_tech: String,
    threshold: String,
    active_profile: String,
    vendor: String,
}

fn read_sys(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn get_upower_info() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let res = run_capture("upower", &["-i", "/org/freedesktop/UPower/devices/battery_BAT0"]);
    if res.success {
        for line in res.stdout.lines() {
            if let Some((k, v)) = line.split_once(':') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    map
}

fn get_tuned_profile() -> String {
    let res = run_capture("tuned-adm", &["active"]);
    if res.success {
        if let Some(idx) = res.stdout.find("Current active profile:") {
            let rest = &res.stdout[idx + "Current active profile:".len()..];
            if let Some(tok) = rest.split_whitespace().next() {
                return tok.to_string();
            }
        }
    }
    "unknown".to_string()
}

fn fetch_battery_data() -> BatteryData {
    let up = get_upower_info();
    let cap_str = read_sys(&format!("{BAT_DIR}/capacity")).unwrap_or_else(|| "0".into());
    let capacity = cap_str.parse::<u32>().unwrap_or(0);
    let status = read_sys(&format!("{BAT_DIR}/status")).unwrap_or_else(|| "Unknown".into());
    let ac_online = read_sys(&format!("{AC_DIR}/online")).as_deref() == Some("1");
    let cycles = read_sys(&format!("{BAT_DIR}/cycle_count"))
        .or_else(|| up.get("charge-cycles").cloned())
        .unwrap_or_else(|| "--".into());
    let tech = read_sys(&format!("{BAT_DIR}/technology"))
        .or_else(|| up.get("technology").cloned())
        .unwrap_or_else(|| "Li-ion".into());
    let vendor = read_sys(&format!("{BAT_DIR}/manufacturer"))
        .or_else(|| up.get("vendor").cloned())
        .unwrap_or_else(|| "ASUSTeK".into());

    let voltage_str = read_sys(&format!("{BAT_DIR}/voltage_now"))
        .and_then(|s| s.parse::<f64>().ok())
        .map(|uv| format!("{:.2} V", uv / 1_000_000.0))
        .or_else(|| up.get("voltage").cloned())
        .unwrap_or_else(|| "--".into());

    let power_w = read_sys(&format!("{BAT_DIR}/power_now"))
        .and_then(|s| s.parse::<f64>().ok())
        .map(|uw| format!("{:.1} W", uw / 1_000_000.0))
        .or_else(|| up.get("energy-rate").cloned())
        .unwrap_or_else(|| "0 W".into());

    let mut health_pct: f32 = 100.0;
    if let Some(cap) = up.get("capacity") {
        if let Ok(v) = cap.trim_end_matches('%').parse::<f32>() {
            health_pct = v;
        }
    } else if let (Some(ef), Some(efd)) = (
        read_sys(&format!("{BAT_DIR}/energy_full")).and_then(|s| s.parse::<f64>().ok()),
        read_sys(&format!("{BAT_DIR}/energy_full_design")).and_then(|s| s.parse::<f64>().ok()),
    ) {
        if efd > 0.0 {
            health_pct = ((ef / efd) * 100.0).min(100.0) as f32;
        }
    }
    health_pct = health_pct.clamp(0.0, 100.0);
    let wear_pct = (100.0 - health_pct).max(0.0);

    let design_wh = up
        .get("energy-full-design")
        .cloned()
        .or_else(|| {
            read_sys(&format!("{BAT_DIR}/energy_full_design"))
                .and_then(|s| s.parse::<f64>().ok())
                .map(|v| format!("{:.2} Wh", v / 1_000_000.0))
        })
        .unwrap_or_else(|| "--".into());

    let thresh_start = up.get("charge-start-threshold").cloned();
    let thresh_end = up
        .get("charge-end-threshold")
        .cloned()
        .or_else(|| read_sys(&format!("{BAT_DIR}/charge_control_end_threshold")));
    let threshold = match (thresh_start, thresh_end) {
        (Some(s), Some(e)) => format!("{s} – {}%", e.trim_end_matches('%')),
        (None, Some(e)) => format!("{}%", e.trim_end_matches('%')),
        _ => "100%".into(),
    };

    let state_text = if status == "Not charging" && capacity >= 99 && ac_online {
        "Fully Charged".to_string()
    } else {
        status.clone()
    };

    let extra_time = up
        .get("time to empty")
        .or_else(|| up.get("time to full"))
        .cloned()
        .unwrap_or_default();
    let source_txt = if ac_online { "AC Power" } else { "On Battery" };
    let mut sub_parts = vec![source_txt.to_string(), format!("Draw: {power_w}")];
    if !extra_time.is_empty() {
        sub_parts.push(extra_time);
    }

    BatteryData {
        capacity,
        status,
        state_text,
        sub_text: sub_parts.join(" • "),
        health_pct,
        wear_pct,
        cycles: format!("{cycles} cycles"),
        design_wh,
        voltage_tech: format!("{voltage_str} ({tech})"),
        threshold,
        active_profile: get_tuned_profile(),
        vendor,
    }
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Refresh,
    DataLoaded(BatteryData),
    SetMode(String),
    SetLidAction(String),
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct BatteryState {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    has_lid: bool,
    lid_action: String,
    data: BatteryData,
}

impl BatteryState {
    fn boot() -> (Self, Task<Message>) {
        let data = fetch_battery_data();
        (
            Self {
                opened_at: Instant::now(),
                has_focused: false,
                cursor_inside: false,
                has_lid: has_lid(),
                lid_action: load_lid_action(),
                data,
            },
            Task::none(),
        )
    }
}

fn update(state: &mut BatteryState, message: Message) -> Task<Message> {
    match message {
        Message::Refresh => Task::perform(run_bg(fetch_battery_data), Message::DataLoaded),
        Message::DataLoaded(data) => {
            state.data = data;
            Task::none()
        }
        Message::SetMode(profile) => Task::perform(
            run_bg(move || {
                let res = run_capture("tuned-adm", &["profile", &profile]);
                if !res.success {
                    let _ = run_capture("pkexec", &["tuned-adm", "profile", &profile]);
                }
                fetch_battery_data()
            }),
            Message::DataLoaded,
        ),
        Message::SetLidAction(action) => {
            save_lid_action(&action);
            state.lid_action = action;
            Task::none()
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

fn kv_row<'a>(k: &'a str, v: impl Into<String>) -> Element<'a, Message> {
    row![
        text(k).size(11).color(theme::TEXT_MUTED).width(Length::Fill),
        text(v.into()).size(11).color(theme::TEXT_LIGHT),
    ]
    .spacing(6)
    .into()
}

fn view(state: &BatteryState) -> Element<'_, Message> {
    let d = &state.data;
    let status_color = if d.status == "Discharging" {
        if d.capacity <= 15 {
            theme::RED
        } else {
            theme::PEACH
        }
    } else {
        theme::GREEN
    };

    let header_card = container(
        row![
            column![
                text(format!("{}%", d.capacity))
                    .size(26)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_WHITE),
                text(&d.state_text).size(12).color(status_color),
                text(&d.sub_text).size(11).color(theme::TEXT_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            column![
                button(text("✕").size(11))
                    .style(theme::action_btn)
                    .padding([4, 10])
                    .on_press(Message::Close),
                button(text("↻").size(11))
                    .style(theme::action_btn)
                    .padding([4, 10])
                    .on_press(Message::Refresh),
            ]
            .spacing(6)
            .align_x(Alignment::End),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::card_style);

    let bar_color = if d.health_pct < 60.0 {
        theme::RED
    } else if d.health_pct < 80.0 {
        theme::PEACH
    } else {
        theme::GREEN
    };

    let health_card = container(
        column![
            text("BATTERY HEALTH & WEAR").size(10).color(theme::TEXT_MUTED),
            progress_bar(0.0..=100.0, d.health_pct)
                .girth(6)
                .style(theme::progress_style(bar_color)),
            kv_row("Battery Health", format!("{:.1}%", d.health_pct)),
            kv_row("Battery Wear", format!("{:.1}%", d.wear_pct)),
            kv_row("Cycle Count", d.cycles.as_str()),
            kv_row("Design Capacity", d.design_wh.as_str()),
            kv_row("Voltage & Tech", d.voltage_tech.as_str()),
            kv_row("Charge Limit", d.threshold.as_str()),
        ]
        .spacing(6),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::card_style);

    let modes = [
        ("powersave", "Powersave"),
        ("balanced", "Balanced"),
        ("throughput-performance", "Performance"),
    ];
    let mut mode_row = row![].spacing(6);
    for (prof, lbl) in modes {
        let active = d.active_profile == prof;
        mode_row = mode_row.push(
            button(container(text(lbl).size(11)).center_x(Length::Fill))
                .width(Length::Fill)
                .padding([5, 6])
                .style(theme::mode_btn(active))
                .on_press(Message::SetMode(prof.to_string())),
        );
    }

    let mode_card = container(
        column![
            text("POWER MODE").size(10).color(theme::TEXT_MUTED),
            mode_row,
            text(format!("Active profile: {} • {}", d.active_profile, d.vendor))
                .size(11)
                .color(theme::TEXT_MUTED),
        ]
        .spacing(6),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::card_style);

    let mut content = column![header_card, health_card, mode_card].spacing(10);

    if state.has_lid {
        let lid_opts = [
            ("suspend", "Sleep"),
            ("lock", "Lock"),
            ("ignore", "Nothing"),
            ("poweroff", "Power Off"),
        ];
        let mut lid_row = row![].spacing(6);
        for (act, lbl) in lid_opts {
            let active = state.lid_action == act;
            lid_row = lid_row.push(
                button(container(text(lbl).size(10)).center_x(Length::Fill))
                    .width(Length::Fill)
                    .padding([5, 4])
                    .style(theme::mode_btn(active))
                    .on_press(Message::SetLidAction(act.to_string())),
            );
        }
        let lid_desc = match state.lid_action.as_str() {
            "suspend" => "Suspend laptop to RAM on lid close",
            "lock" => "Lock screen (swaylock) on lid close",
            "ignore" => "Keep laptop awake when lid is closed",
            "poweroff" => "Shut down laptop on lid close",
            _ => "",
        };
        let lid_card = container(
            column![
                text("LID CLOSE ACTION").size(10).color(theme::TEXT_MUTED),
                lid_row,
                text(lid_desc).size(10).color(theme::TEXT_MUTED),
            ]
            .spacing(6),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .style(theme::card_style);
        content = content.push(lid_card);
    }

    let panel_h = if state.has_lid { 502.0 } else { 412.0 };
    let panel = container(content)
        .padding(12)
        .width(Length::Fixed(344.0))
        .height(Length::Fixed(panel_h))
        .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        78.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &BatteryState) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_secs(3)).map(|_| Message::Refresh),
        ipc::spawn_ipc_listener(SOCK_NAME).map(Message::Ipc),
        iced::event::listen().map(Message::Event),
    ])
}

pub fn run() {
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

    let _ = iced_layershell::application(BatteryState::boot, "waybar-battery", update, view)
        .layer_settings(layer_settings)
        .default_font(theme::FONT_UI)
        .theme(|_: &BatteryState| theme::app_theme())
        .style(|_: &BatteryState, t: &iced::Theme| theme::transparent_style(t))
        .scale_factor(|_: &BatteryState| 1.15)
        .subscription(subscription)
        .run();
}
