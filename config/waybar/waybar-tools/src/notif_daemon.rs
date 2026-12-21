use crate::ipc::{self, SocketGuard};
use crate::theme;
use chrono::{Local, TimeZone};
use futures::SinkExt;
use iced::widget::{button, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{
    Anchor, IcedId, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, StartMode};
use iced_layershell::to_layer_message;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static DAEMON_EVENT_TX: OnceLock<tokio::sync::broadcast::Sender<DaemonEvent>> = OnceLock::new();
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Value as ZValue;

const SOCK_NAME: &str = "notif_popup";
const MAX_HISTORY: usize = 50;
const MAX_VISIBLE_TOASTS: usize = 3;

const DEFAULT_TIMEOUT_LOW: u64 = 2800;
const DEFAULT_TIMEOUT_NORMAL: u64 = 4200;
const DEFAULT_TIMEOUT_CRITICAL: u64 = 8000;
const MAX_TIMEOUT_MS: u64 = 12000;

fn store_path() -> PathBuf {
    ipc::home_dir().join(".config/waybar/notifications_store.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifItem {
    pub id: u32,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub app_icon: String,
    #[serde(default)]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub actions: Vec<(String, String)>,
    #[serde(default)]
    pub has_default: bool,
    #[serde(default = "default_urgency")]
    pub urgency: u8,
    #[serde(default)]
    pub transient: bool,
    #[serde(default)]
    pub sync_tag: String,
    #[serde(default)]
    pub value: Option<i32>,
    #[serde(default)]
    pub timestamp: f64,
    #[serde(default)]
    pub unread: bool,
}

fn default_urgency() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct NotifStore {
    #[serde(default)]
    dnd: bool,
    #[serde(default)]
    notifications: Vec<NotifItem>,
}

fn load_store() -> NotifStore {
    let p = store_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(mut st) = serde_json::from_str::<NotifStore>(&raw) {
            st.notifications.truncate(MAX_HISTORY);
            return st;
        }
    }
    NotifStore::default()
}

fn save_store(dnd: bool, history: &[NotifItem]) {
    let p = store_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = p.with_extension("json.tmp");
    let st = NotifStore {
        dnd,
        notifications: history.iter().take(MAX_HISTORY).cloned().collect(),
    };
    if let Ok(raw) = serde_json::to_string_pretty(&st) {
        if fs::write(&tmp, raw).is_ok() {
            let _ = fs::rename(&tmp, &p);
        }
    }
}

fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let s = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in s.chars() {
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else if ch == '>' && in_tag {
            in_tag = false;
            let t = tag_buf.trim().to_lowercase();
            if t == "br" || t == "br/" || t == "br /" {
                out.push('\n');
            }
        } else if in_tag {
            tag_buf.push(ch);
        } else {
            out.push(ch);
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .trim()
        .to_string()
}

fn format_relative_time(ts: f64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let delta = (now - ts).max(0.0) as u64;
    if delta < 45 {
        "now".to_string()
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else if let Some(dt) = Local.timestamp_opt(ts as i64, 0).single() {
        dt.format("%d %b %H:%M").to_string()
    } else {
        "".to_string()
    }
}

fn parse_actions(actions: &[String]) -> (bool, Vec<(String, String)>) {
    let mut has_default = false;
    let mut buttons = Vec::new();
    let mut i = 0;
    while i + 1 < actions.len() {
        let key = actions[i].as_str();
        let lbl = actions[i + 1].trim();
        if key == "default" {
            has_default = true;
        } else if !lbl.is_empty() {
            buttons.push((key.to_string(), lbl.to_string()));
        }
        i += 2;
    }
    (has_default, buttons)
}

fn build_waybar_payload(dnd: bool, history: &[NotifItem]) -> String {
    let total = history.len();
    let unread = history.iter().filter(|n| n.unread).count();
    let critical = history.iter().any(|n| n.urgency == 2);

    let mut classes = Vec::new();
    let text = if dnd {
        classes.push("dnd");
        if total > 0 {
            classes.push("has-notifs");
            format!("󰂛  {total}")
        } else {
            "󰂛".to_string()
        }
    } else if total == 0 {
        classes.push("empty");
        "󰂚".to_string()
    } else {
        classes.push("has-notifs");
        if critical {
            classes.push("critical");
        }
        if unread > 0 {
            classes.push("unread");
            format!("󱅫  {total}")
        } else {
            format!("󰂚  {total}")
        }
    };

    let mut lines = Vec::new();
    if dnd {
        lines.push("󰂛 Do Not Disturb: ON".to_string());
    } else {
        lines.push("󰂚 Notifications".to_string());
    }

    if total == 0 {
        lines.push("No notifications".to_string());
    } else {
        let unread_part = if unread > 0 {
            format!(" ({unread} new)")
        } else {
            String::new()
        };
        lines.push(format!(
            "{total} notification{}{unread_part}",
            if total == 1 { "" } else { "s" }
        ));
        if let Some(latest) = history.first() {
            let sum: String = latest.summary.chars().take(48).collect();
            lines.push(format!("Latest: {} — {sum}", latest.app_name));
        }
    }
    lines.push(String::new());
    lines.push("Left-click: Notification Center".to_string());
    lines.push("Right-click: Toggle Do Not Disturb".to_string());
    lines.push("Middle-click: Clear all".to_string());

    serde_json::json!({
        "text": text,
        "tooltip": lines.join("\n"),
        "class": classes,
    })
    .to_string()
}

// ---------------- Shared Bridge between D-Bus, IPC, and Iced ----------------

#[derive(Debug, Clone)]
enum DaemonEvent {
    Notify {
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        urgency: u8,
        transient: bool,
        sync_tag: String,
        value: Option<i32>,
        image_path: Option<String>,
        expire_timeout: i32,
        assigned_id: u32,
    },
    CloseByApp(u32),
    IpcCmd(String),
}

#[derive(Clone)]
struct SharedBus {
    next_id: Arc<Mutex<u32>>,
    last_payload: Arc<Mutex<String>>,
    subscribers: Arc<Mutex<Vec<UnixStream>>>,
    event_tx: tokio::sync::broadcast::Sender<DaemonEvent>,
    dbus_sig_tx: tokio::sync::mpsc::UnboundedSender<DbusSignal>,
}

#[derive(Debug, Clone)]
enum DbusSignal {
    Closed(u32, u32),
    ActionInvoked(u32, String),
}

impl SharedBus {
    fn broadcast_payload(&self, payload: String) {
        if let Ok(mut p) = self.last_payload.lock() {
            *p = payload.clone();
        }
        let line = format!("{payload}\n");
        if let Ok(mut subs) = self.subscribers.lock() {
            subs.retain_mut(|s| s.write_all(line.as_bytes()).is_ok());
        }
    }
}

struct NotificationsDbus {
    bus: SharedBus,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl NotificationsDbus {
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".into(),
            "body-markup".into(),
            "actions".into(),
            "icon-static".into(),
            "persistence".into(),
            "action-icons".into(),
        ]
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "WaybarNotif".into(),
            "waybar-tools".into(),
            "2.0-rust".into(),
            "1.2".into(),
        )
    }

    fn close_notification(&self, id: u32) {
        let _ = self.bus.event_tx.send(DaemonEvent::CloseByApp(id));
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, ZValue<'_>>,
        expire_timeout: i32,
    ) -> u32 {
        let urgency = hints
            .get("urgency")
            .and_then(|v| match v {
                ZValue::U8(b) => Some(*b),
                ZValue::I32(i) => Some((*i).clamp(0, 2) as u8),
                ZValue::U32(u) => Some((*u).min(2) as u8),
                _ => None,
            })
            .unwrap_or(1)
            .min(2);

        let transient = hints
            .get("transient")
            .and_then(|v| match v {
                ZValue::Bool(b) => Some(*b),
                ZValue::U8(b) => Some(*b != 0),
                ZValue::I32(i) => Some(*i != 0),
                _ => None,
            })
            .unwrap_or(false);

        let sync_tag = hints
            .get("x-canonical-private-synchronous")
            .or_else(|| hints.get("synchronous"))
            .and_then(|v| match v {
                ZValue::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            .unwrap_or_default();

        let value = hints.get("value").and_then(|v| match v {
            ZValue::I32(i) => Some(*i),
            ZValue::U32(u) => Some(*u as i32),
            ZValue::U8(b) => Some(*b as i32),
            ZValue::I64(i) => Some(*i as i32),
            _ => None,
        });

        let image_path = hints
            .get("image-path")
            .or_else(|| hints.get("image_path"))
            .and_then(|v| match v {
                ZValue::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            });

        let assigned_id = if replaces_id > 0 {
            if let Ok(mut nid) = self.bus.next_id.lock() {
                if replaces_id >= *nid {
                    *nid = replaces_id + 1;
                }
            }
            replaces_id
        } else {
            let mut nid = self.bus.next_id.lock().unwrap();
            let id = *nid;
            *nid += 1;
            id
        };

        let _ = self.bus.event_tx.send(DaemonEvent::Notify {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            urgency,
            transient,
            sync_tag,
            value,
            image_path,
            expire_timeout,
            assigned_id,
        });

        assigned_id
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

// ---------------- Iced Multi-Window Daemon ----------------

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Daemon(DaemonEvent),
    Tick,
    Dismiss(u32),
    HideToast(u32),
    InvokeAction(u32, String),
    ToggleDnd,
    ClearAll,
    CloseCenter,
    Noop,
    Event(Event),
}

struct NotifApp {
    bus: SharedBus,
    history: Vec<NotifItem>,
    dnd: bool,
    active_toasts: Vec<(NotifItem, Instant)>, // (notif, expires_at)
    toast_win: Option<IcedId>,
    center_win: Option<IcedId>,
    center_opened_at: Instant,
    center_has_focused: bool,
    center_cursor_inside: bool,
    last_focus_closed_at: Instant,
}

impl NotifApp {
    fn boot(bus: SharedBus, store: NotifStore) -> (Self, Task<Message>) {
        let payload = build_waybar_payload(store.dnd, &store.notifications);
        bus.broadcast_payload(payload);
        (
            Self {
                bus,
                history: store.notifications,
                dnd: store.dnd,
                active_toasts: Vec::new(),
                toast_win: None,
                center_win: None,
                center_opened_at: Instant::now() - Duration::from_secs(10),
                center_has_focused: false,
                center_cursor_inside: false,
                last_focus_closed_at: Instant::now() - Duration::from_secs(10),
            },
            Task::none(),
        )
    }

    fn sync_status(&self) {
        self.bus
            .broadcast_payload(build_waybar_payload(self.dnd, &self.history));
    }

    fn compute_timeout(expire: i32, urgency: u8, transient: bool) -> Duration {
        let ms = if expire > 0 {
            let e = expire as u64;
            if transient {
                e.clamp(500, 5000)
            } else {
                e.clamp(1500, MAX_TIMEOUT_MS)
            }
        } else if urgency == 0 {
            DEFAULT_TIMEOUT_LOW
        } else if urgency == 2 {
            DEFAULT_TIMEOUT_CRITICAL
        } else {
            DEFAULT_TIMEOUT_NORMAL
        };
        Duration::from_millis(ms)
    }

    fn toast_window_height(&self) -> u32 {
        let mut h = 0u32;
        for (n, _) in &self.active_toasts {
            let mut card = 48u32;
            if !n.summary.is_empty() {
                card += 22;
            }
            if !n.body.is_empty() {
                card += 30;
            }
            if n.value.is_some() {
                card += 12;
            }
            if !n.actions.is_empty() {
                card += 28;
            }
            h += card + 6;
        }
        ((h.max(64) as f32) * 1.15).ceil() as u32
    }

    fn sync_toast_window(&mut self) -> Task<Message> {
        if self.active_toasts.is_empty() {
            if let Some(id) = self.toast_win.take() {
                return Task::done(Message::RemoveWindow(id));
            }
            return Task::none();
        }
        let h = self.toast_window_height();
        if let Some(id) = self.toast_win {
            Task::done(Message::SizeChange { id, size: (360, h) })
        } else {
            let id = IcedId::unique();
            self.toast_win = Some(id);
            Task::done(Message::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((360, h)),
                    exclusive_zone: Some(0),
                    anchor: Anchor::Top | Anchor::Right,
                    layer: Layer::Top,
                    margin: Some((8, 10, 0, 0)),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::Active,
                    events_transparent: false,
                    namespace: Some("waybar-notif-toast".into()),
                },
                id,
            })
        }
    }

    fn open_center(&mut self) -> Task<Message> {
        if self.center_win.is_some() {
            return Task::none();
        }
        ipc::close_other_popups(SOCK_NAME);
        self.active_toasts.clear();
        let t_toast = self.sync_toast_window();

        let id = IcedId::unique();
        self.center_win = Some(id);
        self.center_opened_at = Instant::now();
        self.center_has_focused = false;
        self.center_cursor_inside = false;

        let mut changed = false;
        for n in &mut self.history {
            if n.unread {
                n.unread = false;
                changed = true;
            }
        }
        if changed {
            save_store(self.dnd, &self.history);
            self.sync_status();
        }

        let t_open = Task::done(Message::NewLayerShell {
            settings: NewLayerShellSettings {
                size: None,
                exclusive_zone: Some(0),
                anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
                layer: Layer::Top,
                margin: Some((0, 0, 0, 0)),
                keyboard_interactivity: KeyboardInteractivity::OnDemand,
                output_option: OutputOption::Active,
                events_transparent: false,
                namespace: Some("waybar-notif-center".into()),
            },
            id,
        });
        Task::batch([t_toast, t_open])
    }

    fn close_center(&mut self, by_focus: bool) -> Task<Message> {
        let Some(id) = self.center_win.take() else {
            return Task::none();
        };
        if by_focus {
            self.last_focus_closed_at = Instant::now();
        }
        Task::done(Message::RemoveWindow(id))
    }
}

fn update(state: &mut NotifApp, message: Message) -> Task<Message> {
    match message {
        Message::Daemon(ev) => match ev {
            DaemonEvent::Notify {
                app_name,
                replaces_id,
                app_icon,
                summary,
                body,
                actions,
                urgency,
                transient,
                sync_tag,
                value,
                image_path,
                expire_timeout,
                assigned_id,
            } => {
                let mut nid = assigned_id;
                if replaces_id == 0 && !sync_tag.is_empty() {
                    if let Some((t, _)) = state.active_toasts.iter().find(|(t, _)| t.sync_tag == sync_tag) {
                        nid = t.id;
                    } else if let Some(h) = state.history.iter().find(|h| h.sync_tag == sync_tag) {
                        nid = h.id;
                    }
                }

                let (has_default, action_buttons) = parse_actions(&actions);
                let mut clean_sum = clean_text(&summary);
                let clean_b = clean_text(&body);
                if clean_sum.is_empty() && clean_b.is_empty() {
                    clean_sum = if app_name.is_empty() {
                        "Notification".into()
                    } else {
                        app_name.clone()
                    };
                }
                let app_clean = if app_name.trim().is_empty() {
                    if sync_tag.is_empty() { "Notification" } else { "System" }.to_string()
                } else {
                    app_name.trim().to_string()
                };
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);

                let item = NotifItem {
                    id: nid,
                    app_name: app_clean,
                    app_icon,
                    icon_path: image_path,
                    summary: clean_sum,
                    body: clean_b,
                    actions: action_buttons,
                    has_default,
                    urgency,
                    transient,
                    sync_tag,
                    value,
                    timestamp: ts,
                    unread: state.center_win.is_none(),
                };

                if !transient {
                    state.history.retain(|n| n.id != nid);
                    state.history.insert(0, item.clone());
                    state.history.truncate(MAX_HISTORY);
                    save_store(state.dnd, &state.history);
                }

                state.sync_status();

                let show_toast = state.center_win.is_none() && (transient || !state.dnd);
                if show_toast {
                    let dur = NotifApp::compute_timeout(expire_timeout, urgency, transient);
                    state.active_toasts.retain(|(t, _)| t.id != nid);
                    state.active_toasts.insert(0, (item, Instant::now() + dur));
                    state.active_toasts.truncate(MAX_VISIBLE_TOASTS);
                    return state.sync_toast_window();
                }
                Task::none()
            }
            DaemonEvent::CloseByApp(nid) => {
                state.active_toasts.retain(|(t, _)| t.id != nid);
                let before = state.history.len();
                state.history.retain(|n| n.id != nid);
                if state.history.len() != before {
                    save_store(state.dnd, &state.history);
                }
                let _ = state.bus.dbus_sig_tx.send(DbusSignal::Closed(nid, 3));
                state.sync_status();
                state.sync_toast_window()
            }
            DaemonEvent::IpcCmd(cmd) => match cmd.as_str() {
                "toggle" => {
                    if state.center_win.is_some() {
                        state.close_center(false)
                    } else if state.last_focus_closed_at.elapsed() >= Duration::from_millis(280) {
                        state.open_center()
                    } else {
                        Task::none()
                    }
                }
                "open" => state.open_center(),
                "close" => state.close_center(false),
                "dnd" => update(state, Message::ToggleDnd),
                "clear" => update(state, Message::ClearAll),
                "dismiss-toasts" => {
                    state.active_toasts.clear();
                    state.sync_toast_window()
                }
                "quit" => iced::exit(),
                _ => Task::none(),
            },
        },
        Message::Tick => {
            if state.active_toasts.is_empty() {
                return Task::none();
            }
            let now = Instant::now();
            let mut expired_transient = Vec::new();
            let before = state.active_toasts.len();
            state.active_toasts.retain(|(n, exp)| {
                if *exp <= now {
                    if n.transient {
                        expired_transient.push(n.id);
                    }
                    false
                } else {
                    true
                }
            });
            for nid in expired_transient {
                let _ = state.bus.dbus_sig_tx.send(DbusSignal::Closed(nid, 1));
            }
            if state.active_toasts.len() != before {
                state.sync_toast_window()
            } else {
                Task::none()
            }
        }
        Message::Dismiss(nid) => {
            state.active_toasts.retain(|(t, _)| t.id != nid);
            let before = state.history.len();
            state.history.retain(|n| n.id != nid);
            if state.history.len() != before {
                save_store(state.dnd, &state.history);
            }
            let _ = state.bus.dbus_sig_tx.send(DbusSignal::Closed(nid, 2));
            state.sync_status();
            state.sync_toast_window()
        }
        Message::HideToast(nid) => {
            state.active_toasts.retain(|(t, _)| t.id != nid);
            state.sync_toast_window()
        }
        Message::InvokeAction(nid, key) => {
            let _ = state.bus.dbus_sig_tx.send(DbusSignal::ActionInvoked(nid, key));
            update(state, Message::Dismiss(nid))
        }
        Message::ToggleDnd => {
            state.dnd = !state.dnd;
            save_store(state.dnd, &state.history);
            state.sync_status();
            if state.dnd {
                state.active_toasts.clear();
                return state.sync_toast_window();
            }
            Task::none()
        }
        Message::ClearAll => {
            state.active_toasts.clear();
            let ids: Vec<u32> = state.history.iter().map(|n| n.id).collect();
            state.history.clear();
            save_store(state.dnd, &state.history);
            for nid in ids {
                let _ = state.bus.dbus_sig_tx.send(DbusSignal::Closed(nid, 2));
            }
            state.sync_status();
            state.sync_toast_window()
        }
        Message::CloseCenter => state.close_center(false),
        Message::Event(ev) => match ev {
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => state.close_center(false),
            Event::Mouse(iced::mouse::Event::CursorEntered) => {
                if state.center_win.is_some() {
                    state.center_cursor_inside = true;
                }
                Task::none()
            }
            Event::Mouse(iced::mouse::Event::CursorLeft) => {
                if state.center_win.is_some() {
                    state.center_cursor_inside = false;
                }
                Task::none()
            }
            Event::Window(iced::window::Event::Focused) => {
                if state.center_win.is_some() {
                    state.center_has_focused = true;
                }
                Task::none()
            }
            Event::Window(iced::window::Event::Unfocused) => {
                if state.center_win.is_some()
                    && state.center_has_focused
                    && !state.center_cursor_inside
                    && state.center_opened_at.elapsed() > Duration::from_millis(350)
                {
                    state.close_center(true)
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        },
        _ => Task::none(),
    }
}

fn notif_glyph(n: &NotifItem) -> (&'static str, Color) {
    let sync = n.sync_tag.to_lowercase();
    let glyph = if sync.contains("volume") || sync.contains("audio") {
        "󰕾"
    } else if sync.contains("bright") {
        "󰃠"
    } else if n.urgency == 2 {
        "󰀦"
    } else {
        "󰂚"
    };
    let color = match n.urgency {
        2 => theme::CRIMSON,
        0 => theme::TEXT_MUTED,
        _ => theme::YELLOW,
    };
    (glyph, color)
}

fn toast_card_style(urgency: u8) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| {
        let (bg, border) = match urgency {
            2 => (Color::from_rgba(0.07, 0.03, 0.04, 0.97), theme::CRIMSON),
            0 => (Color::from_rgba(0.03, 0.03, 0.04, 0.96), theme::TEXT_DIM),
            _ => (Color::from_rgba(0.03, 0.03, 0.04, 0.96), theme::YELLOW),
        };
        container::Style {
            background: Some(bg.into()),
            text_color: Some(theme::TEXT_WHITE),
            border: Border {
                color: border,
                width: 1.5,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

fn view(state: &NotifApp, id: IcedId) -> Element<'_, Message> {
    if state.toast_win == Some(id) {
        let mut stack = column![].spacing(6);
        for (n, _) in &state.active_toasts {
            let (glyph, gcol) = notif_glyph(n);
            let nid = n.id;
            let mut card_col = column![row![
                text(glyph).size(13).color(gcol),
                text(n.app_name.to_uppercase())
                    .size(10)
                    .color(theme::TEXT_MUTED)
                    .width(Length::Fill),
                button(text("✕").size(10))
                    .style(theme::action_btn)
                    .padding([1, 5])
                    .on_press(Message::Dismiss(nid)),
            ]
            .spacing(6)
            .align_y(Alignment::Center)]
            .spacing(4);

            if !n.summary.is_empty() {
                card_col = card_col.push(text(&n.summary).size(12).color(theme::TEXT_WHITE));
            }
            if !n.body.is_empty() {
                let short: String = n.body.chars().take(110).collect();
                card_col = card_col.push(text(short).size(11).color(theme::TEXT_LIGHT));
            }
            if let Some(val) = n.value {
                card_col = card_col.push(
                    progress_bar(0.0..=100.0, (val as f32).clamp(0.0, 100.0))
                        .girth(5)
                        .style(theme::progress_style(theme::YELLOW)),
                );
            }
            if !n.actions.is_empty() {
                let mut arow = row![].spacing(6);
                for (k, lbl) in n.actions.iter().take(3) {
                    arow = arow.push(
                        button(text(lbl).size(10))
                            .style(theme::action_btn)
                            .padding([3, 8])
                            .on_press(Message::InvokeAction(nid, k.clone())),
                    );
                }
                card_col = card_col.push(arow);
            }

            let card = container(card_col)
                .padding([8, 10])
                .width(Length::Fill)
                .style(toast_card_style(n.urgency));
            stack = stack.push(card);
        }
        return container(stack).width(Length::Fill).height(Length::Fill).into();
    }

    if state.center_win == Some(id) {
        let total = state.history.len();
        let has_crit = state.history.iter().any(|n| n.urgency == 2);
        let pill_col = if total == 0 {
            theme::TEXT_MUTED
        } else if has_crit {
            theme::CRIMSON
        } else {
            theme::YELLOW
        };
        let sub_txt = if state.dnd {
            "Do Not Disturb enabled".to_string()
        } else if total == 0 {
            "All caught up".to_string()
        } else if total == 1 {
            "1 notification".to_string()
        } else {
            format!("{total} notifications")
        };

        let header_card = container(
            row![
                column![
                    row![
                        text("Notifications").size(13).color(theme::TEXT_WHITE),
                        container(text(total.to_string()).size(10).font(theme::FONT_MONO).color(pill_col))
                            .padding([1, 7])
                            .style(theme::card_alt_style),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(sub_txt).size(10).color(theme::TEXT_MUTED),
                ]
                .spacing(2)
                .width(Length::Fill),
                row![
                    button(text(if state.dnd { "󰂛  DND" } else { "󰂚  DND" }).size(11))
                        .style(theme::warm_btn(state.dnd))
                        .padding([4, 9])
                        .on_press(Message::ToggleDnd),
                    button(text("Clear").size(11))
                        .style(theme::danger_btn)
                        .padding([4, 9])
                        .on_press_maybe(if total > 0 { Some(Message::ClearAll) } else { None }),
                    button(text("✕").size(11))
                        .style(theme::action_btn)
                        .padding([4, 9])
                        .on_press(Message::CloseCenter),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .style(theme::card_style);

        let mut list = column![].spacing(6);
        if state.history.is_empty() {
            list = list.push(
                container(
                    column![
                        text(if state.dnd { "󰂛" } else { "󰂚" })
                            .size(28)
                            .color(theme::TEXT_DIM),
                        text("No notifications").size(12).color(theme::TEXT_MUTED),
                        text(if state.dnd {
                            "Do Not Disturb is silencing popups"
                        } else {
                            "New alerts will show up here"
                        })
                        .size(10)
                        .color(theme::TEXT_DIM),
                    ]
                    .spacing(6)
                    .align_x(Alignment::Center),
                )
                .padding([28, 16])
                .width(Length::Fill)
                .center_x(Length::Fill)
                .style(theme::card_style),
            );
        } else {
            for n in &state.history {
                let (glyph, gcol) = notif_glyph(n);
                let nid = n.id;
                let mut top = row![
                    text(glyph).size(14).color(gcol),
                    text(n.app_name.to_uppercase())
                        .size(10)
                        .color(theme::TEXT_MUTED)
                        .width(Length::Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                if n.unread {
                    top = top.push(text("●").size(8).color(theme::YELLOW));
                }
                top = top
                    .push(
                        text(format_relative_time(n.timestamp))
                            .size(10)
                            .font(theme::FONT_MONO)
                            .color(theme::TEXT_DIM),
                    )
                    .push(
                        button(text("✕").size(10))
                            .style(theme::action_btn)
                            .padding([1, 5])
                            .on_press(Message::Dismiss(nid)),
                    );

                let mut item_col = column![top].spacing(4);
                if !n.summary.is_empty() {
                    item_col = item_col.push(text(&n.summary).size(12).color(theme::TEXT_WHITE));
                }
                if !n.body.is_empty() {
                    let short: String = n.body.chars().take(240).collect();
                    item_col = item_col.push(text(short).size(11).color(theme::TEXT_LIGHT));
                }
                if !n.actions.is_empty() {
                    let mut arow = row![].spacing(6);
                    for (k, lbl) in n.actions.iter().take(4) {
                        arow = arow.push(
                            button(text(lbl).size(10))
                                .style(theme::action_btn)
                                .padding([3, 8])
                                .on_press(Message::InvokeAction(nid, k.clone())),
                        );
                    }
                    item_col = item_col.push(arow);
                }

                let border_col = if n.urgency == 2 {
                    theme::CRIMSON
                } else if n.unread {
                    theme::YELLOW
                } else {
                    theme::BORDER_DIM
                };
                list = list.push(
                    container(item_col)
                        .padding([9, 11])
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(theme::BG_CARD.into()),
                            text_color: Some(theme::TEXT_WHITE),
                            border: Border {
                                color: border_col,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }),
                );
            }
        }

        let panel = container(
            column![header_card, scrollable(list).height(Length::Fill)].spacing(10),
        )
        .padding(12)
        .width(Length::Fixed(364.0))
        .height(Length::Fixed(480.0))
        .style(theme::panel_style);

        return theme::backdrop(
            panel,
            iced::alignment::Horizontal::Right,
            45.0,
            Message::CloseCenter,
            Message::Noop,
        );
    }

    container(text("")).into()
}

fn daemon_event_stream() -> impl futures::Stream<Item = Message> {
    iced::stream::channel(32, |mut output: futures::channel::mpsc::Sender<Message>| async move {
        let Some(tx) = DAEMON_EVENT_TX.get() else {
            return;
        };
        let mut rx = tx.subscribe();
        while let Ok(ev) = rx.recv().await {
            if output.send(Message::Daemon(ev)).await.is_err() {
                break;
            }
        }
    })
}

fn subscription(_state: &NotifApp) -> Subscription<Message> {
    Subscription::batch([
        Subscription::run(daemon_event_stream),
        iced::time::every(Duration::from_millis(250)).map(|_| Message::Tick),
        iced::event::listen().map(Message::Event),
    ])
}

fn start_background_services(bus: SharedBus, mut sig_rx: tokio::sync::mpsc::UnboundedReceiver<DbusSignal>) {
    // 1. UNIX socket IPC server (handles subscribe, status, toggle, dnd, clear, close, quit)
    let ipc_bus = bus.clone();
    std::thread::spawn(move || {
        let path = ipc::socket_path(SOCK_NAME);
        let _ = fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else { return };
        use std::io::Read;
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut buf = [0u8; 256];
            let Ok(n) = s.read(&mut buf) else { continue };
            let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
            if cmd == "subscribe" {
                let _ = s.set_read_timeout(None);
                let initial = ipc_bus
                    .last_payload
                    .lock()
                    .map(|p| format!("{}\n", *p))
                    .unwrap_or_default();
                if s.write_all(initial.as_bytes()).is_ok() {
                    if let Ok(mut subs) = ipc_bus.subscribers.lock() {
                        subs.push(s);
                    }
                }
            } else if cmd == "status" {
                let payload = ipc_bus
                    .last_payload
                    .lock()
                    .map(|p| format!("{}\n", *p))
                    .unwrap_or_default();
                let _ = s.write_all(payload.as_bytes());
            } else if !cmd.is_empty() {
                let _ = ipc_bus.event_tx.send(DaemonEvent::IpcCmd(cmd));
            }
        }
    });

    // 2. D-Bus org.freedesktop.Notifications server
    let dbus_bus = bus.clone();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        rt.block_on(async move {
            let iface = NotificationsDbus { bus: dbus_bus };
            let Ok(conn) = zbus::connection::Builder::session()
                .and_then(|b| b.name("org.freedesktop.Notifications"))
                .and_then(|b| b.serve_at("/org/freedesktop/Notifications", iface))
                .expect("dbus builder")
                .build()
                .await
            else {
                return;
            };

            let obj_server = conn.object_server();
            while let Some(sig) = sig_rx.recv().await {
                if let Ok(iface_ref) = obj_server
                    .interface::<_, NotificationsDbus>("/org/freedesktop/Notifications")
                    .await
                {
                    let emitter = iface_ref.signal_emitter();
                    match sig {
                        DbusSignal::Closed(id, reason) => {
                            let _ = NotificationsDbus::notification_closed(emitter, id, reason).await;
                        }
                        DbusSignal::ActionInvoked(id, key) => {
                            let _ = NotificationsDbus::action_invoked(emitter, id, &key).await;
                        }
                    }
                }
            }
        });
    });
}

pub fn run() {
    let _guard = SocketGuard::new(SOCK_NAME);
    iced_layershell::disable_clipboard();

    let store = load_store();
    let max_id = store.notifications.iter().map(|n| n.id).max().unwrap_or(0);
    let (event_tx, _) = tokio::sync::broadcast::channel(64);
    let _ = DAEMON_EVENT_TX.set(event_tx.clone());
    let (sig_tx, sig_rx) = tokio::sync::mpsc::unbounded_channel();

    let bus = SharedBus {
        next_id: Arc::new(Mutex::new((max_id + 1).max(1))),
        last_payload: Arc::new(Mutex::new(build_waybar_payload(store.dnd, &store.notifications))),
        subscribers: Arc::new(Mutex::new(Vec::new())),
        event_tx,
        dbus_sig_tx: sig_tx,
    };

    start_background_services(bus.clone(), sig_rx);

    let layer_settings = LayerShellSettings {
        start_mode: StartMode::Background,
        ..Default::default()
    };

    let _ = iced_layershell::daemon(
        move || NotifApp::boot(bus.clone(), store.clone()),
        "waybar-notif-daemon",
        update,
        view,
    )
    .layer_settings(layer_settings)
    .default_font(theme::FONT_UI)
    .theme(|_: &NotifApp, _: IcedId| theme::app_theme())
    .style(|_: &NotifApp, t: &iced::Theme| theme::transparent_style(t))
    .scale_factor(|_: &NotifApp, _: IcedId| 1.15)
    .subscription(subscription)
    .run();
}
