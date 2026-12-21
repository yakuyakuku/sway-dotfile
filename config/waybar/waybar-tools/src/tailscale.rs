use crate::cmd::{run_bg, run_capture, run_with_stdin, spawn_detached, which};
use crate::ipc::{self, SocketGuard};
use crate::theme;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Color, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

const SOCK_NAME: &str = "tailscale_popup";

#[derive(Serialize)]
struct WaybarOut<'a> {
    text: &'a str,
    tooltip: String,
    class: &'a str,
}

fn output_empty() {
    let out = WaybarOut {
        text: "",
        tooltip: String::new(),
        class: "empty",
    };
    if let Ok(s) = serde_json::to_string(&out) {
        println!("{s}");
    }
}

fn output_disconnected(state: &str) {
    let out = WaybarOut {
        text: "󰖂",
        tooltip: format!("Tailscale is {state}\nClick to open manager"),
        class: "disconnected",
    };
    if let Ok(s) = serde_json::to_string(&out) {
        println!("{s}");
    }
}

fn run_status() {
    if !which("tailscale") {
        output_empty();
        return;
    }

    let res = run_capture("tailscale", &["status", "--json"]);
    if !res.success || res.stdout.trim().is_empty() {
        output_disconnected("Stopped");
        return;
    }

    let Ok(data) = serde_json::from_str::<Value>(&res.stdout) else {
        output_disconnected("Stopped");
        return;
    };

    let backend = data
        .get("BackendState")
        .and_then(Value::as_str)
        .unwrap_or("Stopped");
    if backend != "Running" {
        output_disconnected(backend);
        return;
    }

    let self_node = data.get("Self").unwrap_or(&Value::Null);
    let my_ip = self_node
        .get("TailscaleIPs")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("Connected");
    let hostname = self_node
        .get("HostName")
        .and_then(Value::as_str)
        .unwrap_or("Device");

    let mut online_peers = Vec::new();
    let mut offline_count = 0usize;

    if let Some(peers) = data.get("Peer").and_then(Value::as_object) {
        for p in peers.values() {
            let name = p.get("HostName").and_then(Value::as_str).unwrap_or("Peer");
            let online = p.get("Online").and_then(Value::as_bool).unwrap_or(false);
            let pip = p
                .get("TailscaleIPs")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            if online {
                online_peers.push(format!("● {name} ({pip})"));
            } else {
                offline_count += 1;
            }
        }
    }

    let mut peer_text = String::new();
    if !online_peers.is_empty() {
        peer_text.push_str("Online Peers:\n  ");
        peer_text.push_str(&online_peers.join("\n  "));
        peer_text.push_str("\n\n");
    }
    if offline_count > 0 {
        peer_text.push_str(&format!("Offline Peers: {offline_count} device(s)\n\n"));
    }

    let tooltip = format!(
        "󰖂 Tailscale: Connected\nIP: {my_ip}\nNode: {hostname}\n\n{peer_text}Left-click: Open Tailscale\nRight-click: Terminal Status"
    );

    let out = WaybarOut {
        text: "󰖂",
        tooltip: tooltip.trim().to_string(),
        class: "connected",
    };
    if let Ok(s) = serde_json::to_string(&out) {
        println!("{s}");
    }
}

// ---------------- Standalone Popup ----------------

#[derive(Debug, Clone)]
struct TsPeer {
    name: String,
    os: String,
    ip: String,
    online: bool,
    direct: bool,
    relay: String,
    exit_node: bool,
    exit_option: bool,
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Debug, Clone)]
struct TsData {
    running: bool,
    backend: String,
    hostname: String,
    version: String,
    my_ip: String,
    relay: String,
    exit_ip: String,
    health: Option<String>,
    auth_url: String,
    peers: Vec<TsPeer>,
}

fn fmt_bytes(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 {
            return if unit == "B" {
                format!("{v:.0} {unit}")
            } else {
                format!("{v:.1} {unit}")
            };
        }
        v /= 1024.0;
    }
    format!("{v:.1} PB")
}

fn fetch_ts_data() -> Result<TsData, String> {
    if !which("tailscale") {
        return Err("tailscale is not installed".into());
    }
    let r = run_capture("tailscale", &["status", "--json"]);
    if !r.success || r.stdout.trim().is_empty() {
        return Err(if r.stderr.trim().is_empty() {
            "tailscale not responding".into()
        } else {
            r.stderr.trim().to_string()
        });
    }
    let data: Value = serde_json::from_str(&r.stdout).map_err(|e| e.to_string())?;
    let backend = data
        .get("BackendState")
        .and_then(Value::as_str)
        .unwrap_or("Stopped")
        .to_string();
    let running = backend == "Running";
    let me = data.get("Self").unwrap_or(&Value::Null);
    let my_ip = data
        .get("TailscaleIPs")
        .or_else(|| me.get("TailscaleIPs"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let hostname = me.get("HostName").and_then(Value::as_str).unwrap_or("?").to_string();
    let version = data
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .split('-')
        .next()
        .unwrap_or("?")
        .to_string();
    let relay = me.get("Relay").and_then(Value::as_str).unwrap_or("").to_string();
    let auth_url = data.get("AuthURL").and_then(Value::as_str).unwrap_or("").to_string();
    let health = data
        .get("Health")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .map(String::from);

    let mut exit_ip = String::new();
    let mut peers = Vec::new();
    if let Some(obj) = data.get("Peer").and_then(Value::as_object) {
        for p in obj.values() {
            let ip = p
                .get("TailscaleIPs")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let exit_node = p.get("ExitNode").and_then(Value::as_bool).unwrap_or(false);
            if exit_node {
                exit_ip = ip.clone();
            }
            peers.push(TsPeer {
                name: p.get("HostName").and_then(Value::as_str).unwrap_or("peer").to_string(),
                os: p.get("OS").and_then(Value::as_str).unwrap_or("?").to_string(),
                ip,
                online: p.get("Online").and_then(Value::as_bool).unwrap_or(false),
                direct: !p.get("CurAddr").and_then(Value::as_str).unwrap_or("").is_empty(),
                relay: p.get("Relay").and_then(Value::as_str).unwrap_or("").to_string(),
                exit_node,
                exit_option: p.get("ExitNodeOption").and_then(Value::as_bool).unwrap_or(false),
                rx_bytes: p.get("RxBytes").and_then(Value::as_u64).unwrap_or(0),
                tx_bytes: p.get("TxBytes").and_then(Value::as_u64).unwrap_or(0),
            });
        }
    }
    peers.sort_by(|a, b| {
        (!a.online)
            .cmp(&(!b.online))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(TsData {
        running,
        backend,
        hostname,
        version,
        my_ip,
        relay,
        exit_ip,
        health,
        auth_url,
        peers,
    })
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Refresh(bool),
    Loaded(Result<TsData, String>),
    Toggle,
    SetExit(String),
    ActionDone(String, Color),
    Copy(String, String),
    OpenTerm,
    Close,
    Noop,
    Ipc(String),
    Event(Event),
}

struct TailscaleState {
    opened_at: Instant,
    has_focused: bool,
    cursor_inside: bool,
    loading: bool,
    busy: bool,
    data: Option<Result<TsData, String>>,
    status: Option<(String, Color)>,
}

impl TailscaleState {
    fn boot() -> (Self, Task<Message>) {
        let mut app = Self {
            opened_at: Instant::now(),
            has_focused: false,
            cursor_inside: false,
            loading: false,
            busy: false,
            data: None,
            status: None,
        };
        let task = update(&mut app, Message::Refresh(false));
        (app, task)
    }
}

fn update(state: &mut TailscaleState, message: Message) -> Task<Message> {
    match message {
        Message::Refresh(keep_status) => {
            if !keep_status {
                state.status = None;
            }
            state.loading = true;
            Task::perform(run_bg(fetch_ts_data), Message::Loaded)
        }
        Message::Loaded(res) => {
            state.loading = false;
            state.busy = false;
            if let Ok(ref d) = res {
                if !d.running && d.backend == "NeedsLogin" && !d.auth_url.is_empty() {
                    state.status = Some((
                        "Login required. Click Connect to open the login page.".into(),
                        theme::PEACH,
                    ));
                }
            }
            state.data = Some(res);
            Task::none()
        }
        Message::Toggle => {
            if state.busy {
                return Task::none();
            }
            state.busy = true;
            let running = state
                .data
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .map(|d| d.running)
                .unwrap_or(false);
            state.status = Some((
                if running { "Disconnecting..." } else { "Connecting..." }.into(),
                theme::PEACH,
            ));
            Task::perform(
                run_bg(move || {
                    if running {
                        let r = run_capture("tailscale", &["down"]);
                        if r.success {
                            spawn_detached(
                                "notify-send",
                                &["Tailscale", "Disconnected", "-i", "network-vpn"],
                            );
                            ("Tailscale disconnected".into(), theme::TEXT_MUTED)
                        } else {
                            (r.stderr.trim().to_string(), theme::RED)
                        }
                    } else {
                        let r = run_capture("tailscale", &["up"]);
                        if r.success {
                            spawn_detached(
                                "notify-send",
                                &["Tailscale", "Connected", "-i", "network-vpn"],
                            );
                            ("Tailscale connected".into(), theme::GREEN)
                        } else {
                            (r.stderr.trim().to_string(), theme::RED)
                        }
                    }
                }),
                |(m, c)| Message::ActionDone(m, c),
            )
        }
        Message::SetExit(ip) => {
            state.status = Some((
                if ip.is_empty() {
                    "Clearing exit node...".into()
                } else {
                    "Setting exit node...".into()
                },
                theme::PEACH,
            ));
            Task::perform(
                run_bg(move || {
                    let arg = format!("--exit-node={ip}");
                    let r = run_capture("tailscale", &["set", &arg]);
                    if r.success {
                        let msg = if ip.is_empty() {
                            "Exit node cleared".into()
                        } else {
                            format!("Exit node: {ip}")
                        };
                        (msg, theme::GREEN)
                    } else {
                        (r.stderr.trim().to_string(), theme::RED)
                    }
                }),
                |(m, c)| Message::ActionDone(m, c),
            )
        }
        Message::ActionDone(msg, col) => {
            state.status = Some((msg, col));
            update(state, Message::Refresh(true))
        }
        Message::Copy(val, what) => {
            let _ = run_with_stdin("wl-copy", &[], val.as_bytes());
            state.status = Some((format!("Copied {what}: {val}"), theme::GREEN));
            Task::none()
        }
        Message::OpenTerm => {
            spawn_detached(
                "kitty",
                &[
                    "--app-id=floating-term",
                    "--",
                    "bash",
                    "-c",
                    "tailscale status; echo; tailscale netcheck 2>&1 | head -30; echo; read -n1 -p 'Press any key...'",
                ],
            );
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

fn view(state: &TailscaleState) -> Element<'_, Message> {
    let running = state
        .data
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|d| d.running)
        .unwrap_or(false);

    let top_row = row![
        text("󰖂  TAILSCALE")
            .size(10)
            .color(theme::TEXT_MUTED)
            .width(Length::Fill),
        button(text(if running { "Disconnect" } else { "Connect" }).size(11))
            .style(if running {
                theme::danger_btn
            } else {
                theme::action_btn
            })
            .padding([4, 10])
            .on_press(Message::Toggle),
        button(text("󰑐").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::Refresh(false)),
        button(text("󰆍").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::OpenTerm),
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::Close),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let mut col = column![top_row].spacing(8);
    if let Some((msg, color)) = &state.status {
        col = col.push(text(msg).size(11).color(*color));
    }

    let mut list = column![].spacing(6);
    if state.loading && state.data.is_none() {
        list = list.push(
            container(text("Checking Tailscale...").size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        );
    } else if let Some(Err(e)) = &state.data {
        let hint = if e.contains("not installed") {
            "Install tailscale to use this module"
        } else {
            "Try: sudo systemctl start tailscaled"
        };
        list = list.push(
            container(
                column![
                    text("Tailscale unavailable").size(12).color(theme::TEXT_WHITE),
                    text(e).size(10).color(theme::TEXT_SUB),
                    text(hint).size(10).color(theme::TEXT_SUB),
                ]
                .spacing(2),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_style),
        );
    } else if let Some(Ok(d)) = &state.data {
        let state_txt = match d.backend.as_str() {
            "Running" => "● Connected",
            "Stopped" => "○ Disconnected",
            "NeedsLogin" => "⚠ Needs login",
            "Starting" => "… Starting",
            other => other,
        };
        let online_cnt = d.peers.iter().filter(|p| p.online).count();
        let mut info = column![
            text("This device").size(12).color(theme::TEXT_WHITE),
            text(format!("{state_txt}  |  {}  |  v{}", d.hostname, d.version))
                .size(10)
                .color(theme::TEXT_SUB),
        ]
        .spacing(2)
        .width(Length::Fill);
        if !d.my_ip.is_empty() {
            info = info.push(text(format!("IP: {}", d.my_ip)).size(10).color(theme::TEXT_SUB));
        }
        if d.running {
            let mut extra = vec![format!("{online_cnt}/{} peers", d.peers.len())];
            if !d.relay.is_empty() {
                extra.push(format!("DERP {}", d.relay));
            }
            extra.push(format!(
                "exit: {}",
                if d.exit_ip.is_empty() { "none" } else { &d.exit_ip }
            ));
            info = info.push(text(extra.join("  |  ")).size(10).color(theme::TEXT_SUB));
        }
        if let Some(h) = &d.health {
            info = info.push(text(format!("⚠ {h}")).size(10).color(theme::PEACH));
        }

        let mut btns = column![].spacing(4);
        if !d.my_ip.is_empty() {
            btns = btns.push(
                button(text("Copy").size(10))
                    .style(theme::action_btn)
                    .padding([4, 8])
                    .on_press(Message::Copy(d.my_ip.clone(), "IP".into())),
            );
            if !d.exit_ip.is_empty() {
                btns = btns.push(
                    button(text("Stop exit").size(10))
                        .style(theme::danger_btn)
                        .padding([4, 8])
                        .on_press(Message::SetExit(String::new())),
                );
            }
        }

        list = list.push(
            container(row![info, btns].spacing(6).align_y(Alignment::Center))
                .padding([8, 10])
                .width(Length::Fill)
                .style(if d.running {
                    theme::card_connected_style
                } else {
                    theme::card_style
                }),
        );

        if d.running {
            if d.peers.is_empty() {
                list = list.push(
                    container(
                        text("No other devices in this tailnet.")
                            .size(11)
                            .color(theme::TEXT_MUTED),
                    )
                    .padding([20, 0])
                    .center_x(Length::Fill),
                );
            }
            for p in &d.peers {
                let mut tags = vec![
                    if p.online { "●".into() } else { "○".into() },
                    p.os.clone(),
                    p.ip.clone(),
                ];
                if p.online {
                    if p.direct {
                        tags.push("direct".into());
                    } else if !p.relay.is_empty() {
                        tags.push(format!("relay {}", p.relay));
                    } else {
                        tags.push("idle".into());
                    }
                }
                if p.exit_node {
                    tags.push("EXIT".into());
                }
                let mut p_info = column![
                    text(&p.name).size(12).color(theme::TEXT_WHITE),
                    text(tags.join("  ")).size(10).color(theme::TEXT_SUB),
                ]
                .spacing(2)
                .width(Length::Fill);
                if p.rx_bytes > 0 || p.tx_bytes > 0 {
                    p_info = p_info.push(
                        text(format!("↓ {}  ↑ {}", fmt_bytes(p.rx_bytes), fmt_bytes(p.tx_bytes)))
                            .size(10)
                            .color(theme::TEXT_DIM),
                    );
                }

                let mut p_btns = row![].spacing(4);
                if !p.ip.is_empty() {
                    p_btns = p_btns.push(
                        button(text("Copy").size(10))
                            .style(theme::action_btn)
                            .padding([4, 8])
                            .on_press(Message::Copy(p.ip.clone(), "IP".into())),
                    );
                }
                if p.exit_option && p.online && !p.ip.is_empty() && !p.exit_node {
                    p_btns = p_btns.push(
                        button(text("Exit").size(10))
                            .style(theme::primary_btn)
                            .padding([4, 8])
                            .on_press(Message::SetExit(p.ip.clone())),
                    );
                }

                list = list.push(
                    container(row![p_info, p_btns].spacing(6).align_y(Alignment::Center))
                        .padding([8, 10])
                        .width(Length::Fill)
                        .style(if p.exit_node {
                            theme::card_connected_style
                        } else {
                            theme::card_style
                        }),
                );
            }
        }
    }

    col = col.push(scrollable(list).height(Length::Fill));

    let panel = container(col)
        .padding(12)
        .width(Length::Fixed(384.0))
        .height(Length::Fixed(440.0))
        .style(theme::panel_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        72.0,
        Message::Close,
        Message::Noop,
    )
}

fn subscription(_state: &TailscaleState) -> Subscription<Message> {
    Subscription::batch([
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

    let _ = iced_layershell::application(TailscaleState::boot, "waybar-tailscale", update, view)
        .layer_settings(layer_settings)
        .default_font(theme::FONT_UI)
        .theme(|_: &TailscaleState| theme::app_theme())
        .style(|_: &TailscaleState, t: &iced::Theme| theme::transparent_style(t))
        .scale_factor(|_: &TailscaleState| 1.15)
        .subscription(subscription)
        .run();
}

pub fn run(args: &[String]) {
    match args.first().map(String::as_str) {
        Some("--popup") | Some("popup") => run_popup(),
        _ => run_status(),
    }
}
