use crate::cmd::{run_capture, spawn_detached};
use crate::ipc::{self, SocketGuard};
use crate::theme;
use iced::widget::{button, column, container, row, slider, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SOCK_NAME: &str = "display_popup";

fn state_path() -> PathBuf {
    ipc::home_dir().join(".config/waybar/nightlight_state.json")
}

fn get_brightness() -> u32 {
    let res = run_capture("brightnessctl", &["-m"]);
    if res.success {
        let parts: Vec<&str> = res.stdout.trim().split(',').collect();
        if parts.len() >= 4 {
            if let Some(pct) = parts[3].strip_suffix('%') {
                if let Ok(v) = pct.parse::<u32>() {
                    return v.clamp(5, 100);
                }
            }
        }
    }
    100
}

fn is_wlsunset_running() -> bool {
    run_capture("pgrep", &["-x", "wlsunset"]).success
}

fn load_night_temp() -> u32 {
    if let Ok(s) = fs::read_to_string(state_path()) {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            if let Some(t) = v.get("temp").and_then(Value::as_u64) {
                return (t as u32).clamp(2500, 6000);
            }
        }
    }
    3800
}

fn save_night_temp(temp: u32) {
    let p = state_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(p, format!("{{\"temp\": {temp}}}"));
}

fn apply_wlsunset(enabled: bool, temp: u32) {
    let _ = run_capture("pkill", &["-x", "wlsunset"]);
    if enabled {
        let t = temp.clamp(2500, 6000);
        save_night_temp(t);
        let t_s = t.to_string();
        let t_hi = (t + 1).to_string();
        spawn_detached("wlsunset", &["-t", &t_s, "-T", &t_hi]);
    }
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    BrightnessChanged(u32),
    NightTempChanged(u32),
    NightTempRelease,
    ToggleNight,
    SetNightPreset(u32),
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct DisplayState {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    brightness: u32,
    night_active: bool,
    night_temp: u32,
}

impl DisplayState {
    fn new() -> Self {
        Self {
            opened_at: Instant::now(),
            has_focused: false,
            cursor_inside: false,
            brightness: get_brightness(),
            night_active: is_wlsunset_running(),
            night_temp: load_night_temp(),
        }
    }
}

fn update(state: &mut DisplayState, message: Message) -> Task<Message> {
    match message {
        Message::BrightnessChanged(val) => {
            state.brightness = val.clamp(5, 100);
            let arg = format!("{}%", state.brightness);
            spawn_detached("brightnessctl", &["set", &arg]);
            Task::none()
        }
        Message::NightTempChanged(val) => {
            state.night_temp = (val / 100) * 100;
            state.night_active = true;
            Task::none()
        }
        Message::NightTempRelease => {
            if state.night_active {
                apply_wlsunset(true, state.night_temp);
            }
            Task::none()
        }
        Message::ToggleNight => {
            state.night_active = !state.night_active;
            apply_wlsunset(state.night_active, state.night_temp);
            Task::none()
        }
        Message::SetNightPreset(temp) => {
            if temp == 0 {
                state.night_active = false;
                apply_wlsunset(false, state.night_temp);
            } else {
                state.night_temp = temp;
                state.night_active = true;
                apply_wlsunset(true, temp);
            }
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

fn view(state: &DisplayState) -> Element<'_, Message> {
    let top_row = row![
        text("󰃠  DISPLAY & NIGHT LIGHT")
            .size(10)
            .color(theme::TEXT_MUTED)
            .width(Length::Fill),
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([4, 10])
            .on_press(Message::Close),
    ]
    .align_y(Alignment::Center);

    let mut b_presets = row![].spacing(6);
    for pct in [25u32, 50, 75, 100] {
        let active = state.brightness.abs_diff(pct) <= 2;
        b_presets = b_presets.push(
            button(container(text(format!("{pct}%")).size(11)).center_x(Length::Fill))
                .width(Length::Fill)
                .padding([4, 6])
                .style(theme::mode_btn(active))
                .on_press(Message::BrightnessChanged(pct)),
        );
    }

    let bright_card = container(
        column![
            row![
                text("󰃠  Brightness").size(12).color(theme::TEXT_WHITE).width(Length::Fill),
                text(format!("{}%", state.brightness))
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_LIGHT),
            ],
            slider(5..=100, state.brightness, Message::BrightnessChanged)
                .style(theme::slider_style(theme::TEXT_WHITE)),
            b_presets,
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::card_style);

    let night_val = if state.night_active {
        format!("{}K", state.night_temp)
    } else {
        "Off".to_string()
    };

    let mut n_presets = row![].spacing(6);
    for (temp, lbl) in [(2700u32, "Candle"), (3500, "Warm"), (4500, "Soft"), (0, "Day")] {
        let active = (!state.night_active && temp == 0)
            || (state.night_active && temp > 0 && state.night_temp.abs_diff(temp) <= 150);
        n_presets = n_presets.push(
            button(container(text(lbl).size(11)).center_x(Length::Fill))
                .width(Length::Fill)
                .padding([4, 6])
                .style(theme::warm_btn(active))
                .on_press(Message::SetNightPreset(temp)),
        );
    }

    let night_card = container(
        column![
            row![
                text("󰖔  Night Light").size(12).color(theme::TEXT_WHITE).width(Length::Fill),
                text(night_val)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_LIGHT),
                button(text(if state.night_active { "On" } else { "Off" }).size(11))
                    .style(theme::warm_btn(state.night_active))
                    .padding([3, 10])
                    .on_press(Message::ToggleNight),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            slider(2500..=6000, state.night_temp, Message::NightTempChanged)
                .step(100u32)
                .on_release(Message::NightTempRelease)
                .style(theme::slider_style(theme::PEACH)),
            n_presets,
            text("Lower Kelvin = warmer amber light for night")
                .size(10)
                .color(theme::TEXT_MUTED),
        ]
        .spacing(8),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::card_style);

    let panel = container(column![top_row, bright_card, night_card].spacing(10))
        .padding(12)
        .width(Length::Fixed(354.0))
        .height(Length::Fixed(306.0))
        .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        152.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &DisplayState) -> Subscription<Message> {
    Subscription::batch([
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

    let _ = iced_layershell::application(DisplayState::new, "waybar-display", update, view)
        .layer_settings(layer_settings)
        .default_font(theme::FONT_UI)
        .theme(|_: &DisplayState| theme::app_theme())
        .style(|_: &DisplayState, t: &iced::Theme| theme::transparent_style(t))
        .scale_factor(|_: &DisplayState| 1.15)
        .subscription(subscription)
        .run();
}
