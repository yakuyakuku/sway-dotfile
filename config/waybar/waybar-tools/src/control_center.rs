use crate::audio::{self, AudioData};
use crate::cmd::{
    run_bg, run_capture, run_capture_bytes, run_capture_timeout, run_with_stdin, spawn_detached,
    spawn_shell_detached, which,
};
use crate::ipc::{self, SocketGuard};
use crate::sysinfo::{SystemSampler, SystemSnapshot};
use crate::theme;
use iced::widget::{
    button, column, container, image, operation, progress_bar, row, scrollable, slider, text,
    text_input, Id, Space,
};
use iced::{Alignment, Color, ContentFit, Element, Event, Length, Subscription, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::LayerShellSettings;
use iced_layershell::to_layer_message;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SOCK_NAME: &str = "control_center";

const CLIP_FOLDER_ALL: &str = "All";
const CLIP_FOLDER_PINNED: &str = "󰐃  Pinned";
const CLIP_FOLDER_CODE: &str = "󰅩  Code";
const CLIP_FOLDER_NOTES: &str = "󰎤  Notes";
const CLIP_FOLDERS: &[&str] = &[CLIP_FOLDER_ALL, CLIP_FOLDER_PINNED, CLIP_FOLDER_CODE, CLIP_FOLDER_NOTES];
const CLIP_TARGET_FOLDERS: &[&str] = &[CLIP_FOLDER_PINNED, CLIP_FOLDER_CODE, CLIP_FOLDER_NOTES];

fn normalize_clip_folder(f: &str) -> String {
    if f.is_empty() {
        return CLIP_FOLDER_PINNED.to_string();
    }
    if f.contains("Pinned") {
        CLIP_FOLDER_PINNED.to_string()
    } else if f.contains("Code") {
        CLIP_FOLDER_CODE.to_string()
    } else if f.contains("Notes") {
        CLIP_FOLDER_NOTES.to_string()
    } else if f.contains("All") {
        CLIP_FOLDER_ALL.to_string()
    } else {
        f.to_string()
    }
}

fn clip_store_path() -> PathBuf {
    ipc::home_dir().join(".config/waybar/clipboard_store.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PinnedClip {
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    timestamp: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClipStore {
    #[serde(default)]
    pinned: Vec<PinnedClip>,
    #[serde(default)]
    folders: Vec<String>,
}

fn load_clip_store() -> ClipStore {
    let p = clip_store_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(mut store) = serde_json::from_str::<ClipStore>(&raw) {
            for item in &mut store.pinned {
                item.folder = normalize_clip_folder(&item.folder);
            }
            store.folders = CLIP_FOLDERS.iter().map(|s| s.to_string()).collect();
            return store;
        }
    }
    let def = ClipStore {
        pinned: Vec::new(),
        folders: CLIP_FOLDERS.iter().map(|s| s.to_string()).collect(),
    };
    save_clip_store(&def);
    def
}

fn save_clip_store(store: &ClipStore) {
    let p = clip_store_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string_pretty(store) {
        let _ = fs::write(p, raw);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Network,
    Audio,
    Bluetooth,
    Clipboard,
    System,
}

impl Tab {
    fn from_str(s: &str) -> Self {
        match s {
            "audio" | "sound" => Self::Audio,
            "bluetooth" => Self::Bluetooth,
            "clipboard" => Self::Clipboard,
            "system" => Self::System,
            _ => Self::Network,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Audio => "audio",
            Self::Bluetooth => "bluetooth",
            Self::Clipboard => "clipboard",
            Self::System => "system",
        }
    }
}

// ---------------- Data models ----------------

#[derive(Debug, Clone)]
struct WifiNet {
    in_use: bool,
    ssid: String,
    signal: String,
    security: String,
    saved_uuid: Option<String>,
}

#[derive(Debug, Clone)]
struct WifiActionResult {
    ok: bool,
    msg: String,
    connected_ssid: Option<String>,
    is_portal: bool,
    prompt_ssid: Option<String>,
    prompt_uuid: Option<String>,
    refresh: bool,
}

#[derive(Debug, Clone)]
struct BtDevice {
    mac: String,
    name: String,
    icon: &'static str,
    connected: bool,
    is_raw_mac: bool,
}

#[derive(Debug, Clone)]
struct BtData {
    powered: bool,
    paired: Vec<BtDevice>,
    nearby: Vec<BtDevice>,
}

// ---------------- Wi-Fi Helpers ----------------

fn list_wifi_profile_uuids() -> HashSet<String> {
    let mut set = HashSet::new();
    let res = run_capture_timeout(4, "nmcli", &["-t", "-f", "UUID,TYPE", "con", "show"]);
    for line in res.stdout.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 2 && (parts[1] == "802-11-wireless" || parts[1] == "wifi") {
            set.insert(parts[0].to_string());
        }
    }
    set
}

fn unbind_interface_name(conn_uuid: &str) {
    let _ = run_capture_timeout(
        4,
        "nmcli",
        &["con", "mod", "uuid", conn_uuid, "connection.interface-name", ""],
    );
}

fn is_wifi_secret_error(err: &str) -> bool {
    let low = err.to_lowercase();
    [
        "passwd-file",
        "--ask",
        "802-11-wireless-security.psk",
        "secrets were required",
        "no-secrets",
        "no secrets",
    ]
    .iter()
    .any(|t| low.contains(t))
}

fn is_interface_mismatch_error(err: &str) -> bool {
    let low = err.to_lowercase();
    low.contains("mismatching interface name") || low.contains("no suitable device found")
}

fn fetch_wifi_list(force_rescan: bool) -> Vec<WifiNet> {
    let mut saved: HashMap<String, String> = HashMap::new();
    let c_res = run_capture_timeout(4, "nmcli", &["-t", "-f", "NAME,UUID,TYPE", "con", "show"]);
    for line in c_res.stdout.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 3 && (parts[2] == "802-11-wireless" || parts[2] == "wifi") {
            let name = parts[0].to_string();
            let uuid = parts[1].to_string();
            let s_res = run_capture_timeout(3, "nmcli", &["-g", "802-11-wireless.ssid", "con", "show", &uuid]);
            let ssid = s_res.stdout.trim();
            let ssid = if ssid.is_empty() { name.clone() } else { ssid.to_string() };
            saved.insert(ssid, uuid.clone());
            saved.insert(name, uuid);
        }
    }

    let res = if force_rescan {
        run_capture_timeout(
            10,
            "nmcli",
            &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list", "--rescan", "yes"],
        )
    } else {
        // Use cached scan results (~20ms) instead of triggering a 2s radio scan on every open/refresh
        run_capture_timeout(
            4,
            "nmcli",
            &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list", "--rescan", "no"],
        )
    };

    let mut nets: Vec<WifiNet> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for line in res.stdout.lines() {
        if line.is_empty() {
            continue;
        }
        let escaped = line.replace(r"\:", "__COLON__");
        let parts: Vec<&str> = escaped.split(':').collect();
        if parts.len() < 3 {
            continue;
        }
        let in_use = parts[0].trim() == "*";
        let ssid = parts[1].replace("__COLON__", ":").trim().to_string();
        let signal = parts[2].replace("__COLON__", ":").trim().to_string();
        let sec = parts
            .get(3)
            .map(|s| s.replace("__COLON__", ":").trim().to_string())
            .unwrap_or_else(|| "Open".into());
        if ssid.is_empty() {
            continue;
        }
        if seen.contains(&ssid) {
            if in_use {
                if let Some(n) = nets.iter_mut().find(|n| n.ssid == ssid) {
                    n.in_use = true;
                    n.signal = signal;
                }
            }
            continue;
        }
        seen.insert(ssid.clone());
        let saved_uuid = saved.get(&ssid).cloned();
        nets.push(WifiNet {
            in_use,
            ssid,
            signal,
            security: sec,
            saved_uuid,
        });
    }
    nets.sort_by_key(|n| !n.in_use);
    nets
}

const WIFI_PASS_INPUT_ID: &str = "wifi-pass-input";
const HIDDEN_SSID_INPUT_ID: &str = "hidden-ssid-input";
const HIDDEN_PASS_INPUT_ID: &str = "hidden-pass-input";
const ADD_CLIP_INPUT_ID: &str = "add-clip-input";
const CLIP_SEARCH_INPUT_ID: &str = "clip-search-input";

fn read_clipboard_text() -> String {
    let res = run_capture_timeout(2, "wl-paste", &["--no-newline", "--type", "text/plain"]);
    let raw = if res.success && !res.stdout.is_empty() {
        res.stdout
    } else {
        let fb = run_capture_timeout(2, "wl-paste", &["--no-newline"]);
        if fb.success { fb.stdout } else { String::new() }
    };
    raw.chars().filter(|c| !c.is_control()).collect()
}

fn check_portal_state() -> bool {
    // Read NetworkManager's cached connectivity state (~10ms) without forcing a blocking HTTP probe
    let res = run_capture_timeout(2, "nmcli", &["-t", "networking", "connectivity"]);
    res.stdout.trim().eq_ignore_ascii_case("portal")
}

fn wifi_connect_saved(uuid: String, ssid: String) -> WifiActionResult {
    let mut res = run_capture_timeout(18, "nmcli", &["--wait", "15", "con", "up", "uuid", &uuid]);
    let mut err = format!("{}\n{}", res.stderr.trim(), res.stdout.trim()).trim().to_string();
    if !res.success && is_interface_mismatch_error(&err) {
        unbind_interface_name(&uuid);
        res = run_capture_timeout(18, "nmcli", &["--wait", "15", "con", "up", "uuid", &uuid]);
        err = format!("{}\n{}", res.stderr.trim(), res.stdout.trim()).trim().to_string();
    }
    if res.success {
        let is_portal = check_portal_state();
        WifiActionResult {
            ok: true,
            msg: format!("Connected to {ssid}!"),
            connected_ssid: Some(ssid),
            is_portal,
            prompt_ssid: None,
            prompt_uuid: None,
            refresh: true,
        }
    } else if is_wifi_secret_error(&err) {
        WifiActionResult {
            ok: false,
            msg: format!("Password required for {ssid}"),
            connected_ssid: None,
            is_portal: false,
            prompt_ssid: Some(ssid),
            prompt_uuid: Some(uuid),
            refresh: false,
        }
    } else {
        let first = err.lines().next().unwrap_or("Connection failed").to_string();
        WifiActionResult {
            ok: false,
            msg: format!("Error: {first}"),
            connected_ssid: None,
            is_portal: false,
            prompt_ssid: None,
            prompt_uuid: None,
            refresh: false,
        }
    }
}

fn wifi_connect_new(ssid: String, pwd: String, existing_uuid: Option<String>, hidden: bool) -> WifiActionResult {
    if let Some(u) = existing_uuid {
        let mod_res = run_capture_timeout(
            5,
            "nmcli",
            &[
                "con", "mod", "uuid", &u,
                "connection.interface-name", "",
                "802-11-wireless-security.key-mgmt", "wpa-psk",
                "802-11-wireless-security.psk", &pwd,
                "802-11-wireless-security.psk-flags", "0",
            ],
        );
        let res = if mod_res.success {
            run_capture_timeout(18, "nmcli", &["--wait", "15", "con", "up", "uuid", &u])
        } else {
            mod_res
        };
        if res.success {
            let is_portal = check_portal_state();
            return WifiActionResult {
                ok: true,
                msg: format!("Connected to {ssid}!"),
                connected_ssid: Some(ssid),
                is_portal,
                prompt_ssid: None,
                prompt_uuid: None,
                refresh: true,
            };
        }
        let err = if !res.stderr.trim().is_empty() { res.stderr } else { res.stdout };
        if is_wifi_secret_error(&err) {
            return WifiActionResult {
                ok: false,
                msg: format!("Wrong password for {ssid} — try again"),
                connected_ssid: None,
                is_portal: false,
                prompt_ssid: Some(ssid),
                prompt_uuid: Some(u),
                refresh: false,
            };
        }
        let first = err.trim().lines().next().unwrap_or("Connection failed");
        return WifiActionResult {
            ok: false,
            msg: format!("Error: {first}"),
            connected_ssid: None,
            is_portal: false,
            prompt_ssid: None,
            prompt_uuid: None,
            refresh: false,
        };
    }

    let before = list_wifi_profile_uuids();
    let mut args = vec!["--wait", "15", "dev", "wifi", "connect", &ssid];
    if hidden {
        args.extend(["hidden", "yes"]);
    }
    if !pwd.is_empty() {
        args.extend(["password", &pwd]);
    }
    let res = run_capture_timeout(18, "nmcli", &args);
    let after = list_wifi_profile_uuids();
    let created: Vec<String> = after.difference(&before).cloned().collect();

    if res.success {
        for u in &created {
            unbind_interface_name(u);
        }
        let is_portal = check_portal_state();
        WifiActionResult {
            ok: true,
            msg: format!("Connected to {ssid}!"),
            connected_ssid: Some(ssid),
            is_portal,
            prompt_ssid: None,
            prompt_uuid: None,
            refresh: true,
        }
    } else {
        for u in &created {
            let _ = run_capture_timeout(4, "nmcli", &["con", "delete", "uuid", u]);
        }
        let err = if !res.stderr.trim().is_empty() { res.stderr } else { res.stdout };
        if is_wifi_secret_error(&err) {
            let msg = if pwd.is_empty() {
                format!("Password required for {ssid}")
            } else {
                format!("Authentication failed for {ssid} — check password")
            };
            WifiActionResult {
                ok: false,
                msg,
                connected_ssid: None,
                is_portal: false,
                prompt_ssid: if hidden { None } else { Some(ssid) },
                prompt_uuid: None,
                refresh: false,
            }
        } else {
            let first = err.trim().lines().next().unwrap_or("Connection failed");
            WifiActionResult {
                ok: false,
                msg: format!("Error: {first}"),
                connected_ssid: None,
                is_portal: false,
                prompt_ssid: None,
                prompt_uuid: None,
                refresh: false,
            }
        }
    }
}

// ---------------- Bluetooth Helpers ----------------

fn fetch_bt_data() -> BtData {
    let show = run_capture("bluetoothctl", &["show"]).stdout;
    let powered = show.contains("Powered: yes");
    let mut paired = Vec::new();
    let mut nearby = Vec::new();
    if !powered {
        return BtData { powered, paired, nearby };
    }

    let parse_macs = |out: &str| -> HashSet<String> {
        out.lines()
            .filter_map(|l| l.strip_prefix("Device "))
            .filter_map(|r| r.split_whitespace().next())
            .map(String::from)
            .collect()
    };

    let paired_macs = parse_macs(&run_capture("bluetoothctl", &["devices", "Paired"]).stdout);
    let conn_macs = parse_macs(&run_capture("bluetoothctl", &["devices", "Connected"]).stdout);

    let mut paired_info = HashMap::new();
    for pm in &paired_macs {
        let info = run_capture("bluetoothctl", &["info", pm]).stdout.to_lowercase();
        paired_info.insert(pm.clone(), info);
    }

    let all = run_capture("bluetoothctl", &["devices"]).stdout;
    for line in all.lines() {
        let Some(rest) = line.strip_prefix("Device ") else { continue };
        let mut split = rest.splitn(2, ' ');
        let Some(mac) = split.next() else { continue };
        let name = split.next().unwrap_or(mac).trim().to_string();
        let is_paired = paired_macs.contains(mac);
        let connected = conn_macs.contains(mac);

        let icon = if is_paired {
            let info = paired_info.get(mac).map(String::as_str).unwrap_or("");
            if info.contains("audio") || info.contains("sound") || info.contains("headset") || info.contains("headphone") {
                "󰋋"
            } else if info.contains("phone") {
                "󰄜"
            } else if info.contains("keyboard") {
                "󰌌"
            } else if info.contains("mouse") {
                "󰍽"
            } else if info.contains("computer") {
                "󰌢"
            } else {
                "󰂯"
            }
        } else {
            let nl = name.to_lowercase();
            if ["audio", "sound", "headset", "headphone", "bud", "airpod", "wh-"].iter().any(|w| nl.contains(w)) {
                "󰋋"
            } else if ["phone", "oppo", "galaxy", "iphone", "redmi", "pixel"].iter().any(|w| nl.contains(w)) {
                "󰄜"
            } else if ["desktop", "laptop", "pc"].iter().any(|w| nl.contains(w)) {
                "󰌢"
            } else if nl.contains("keyboard") {
                "󰌌"
            } else if nl.contains("mouse") {
                "󰍽"
            } else {
                "󰂯"
            }
        };

        if is_paired {
            paired.push(BtDevice {
                mac: mac.to_string(),
                name,
                icon,
                connected,
                is_raw_mac: false,
            });
        } else {
            let is_raw = name == mac || name == mac.replace(':', "-");
            nearby.push(BtDevice {
                mac: mac.to_string(),
                name,
                icon,
                connected: false,
                is_raw_mac: is_raw,
            });
        }
    }
    nearby.sort_by(|a, b| {
        a.is_raw_mac
            .cmp(&b.is_raw_mac)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    BtData { powered, paired, nearby }
}

// ---------------- Clipboard Helpers ----------------

#[derive(Debug, Clone)]
struct ClipHistEntry {
    id: String,
    preview: String,
    image: Option<image::Handle>,
    image_label: Option<String>,
}

fn is_raw_webp(preview: &str) -> bool {
    let t = preview.trim_start();
    t.starts_with("RIFF") && t.contains("WEBP")
}

fn is_clip_image(preview: &str) -> bool {
    if is_raw_webp(preview) {
        return true;
    }
    let low = preview.trim().to_lowercase();
    low.starts_with("[[ binary data ")
        && ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff", "avif"]
            .iter()
            .any(|ext| low.contains(ext))
}

fn format_image_meta(preview: &str) -> String {
    if is_raw_webp(preview) {
        return "WEBP".to_string();
    }
    // Example: "[[ binary data 286 KiB png 796x811 ]]" -> "PNG • 796x811 • 286 KiB"
    let inner = preview
        .trim()
        .trim_start_matches("[[")
        .trim_end_matches("]]")
        .trim();
    let rest = inner.strip_prefix("binary data").unwrap_or(inner).trim();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.len() >= 4 {
        let size = format!("{} {}", tokens[0], tokens[1]);
        let fmt = tokens[2].to_uppercase();
        let dims = tokens[3];
        format!("{fmt} • {dims} • {size}")
    } else if !rest.is_empty() {
        rest.to_string()
    } else {
        "Image".to_string()
    }
}

fn fetch_cliphist() -> Vec<ClipHistEntry> {
    let res = run_capture("cliphist", &["list"]);
    let mut out = Vec::new();
    for (idx, line) in res.stdout.lines().enumerate() {
        if let Some((id, preview)) = line.split_once('\t') {
            let mut handle = None;
            let mut img_label = None;
            if is_clip_image(preview) {
                img_label = Some(format_image_meta(preview));
                if idx < 40 {
                    if let Some(bytes) = run_capture_bytes("cliphist", &["decode", id]) {
                        if !bytes.is_empty() {
                            handle = Some(image::Handle::from_bytes(bytes));
                        }
                    }
                }
            }
            out.push(ClipHistEntry {
                id: id.to_string(),
                preview: preview.to_string(),
                image: handle,
                image_label: img_label,
            });
        }
    }
    out
}

// ---------------- Iced App ----------------

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    SwitchTab(Tab),
    Close,
    Noop,
    PowerCmd(&'static str),
    Ipc(String),
    Event(Event),
    PasteShortcut,
    ClipAddPasted(String),
    ClipSearchPasted(String),
    SystemTick,

    // Network
    WifiRefresh(bool),
    WifiLoaded(Vec<WifiNet>),
    WifiPortalState(bool),
    WifiOpenPortal,
    WifiOpenManager,
    WifiToggleHidden,
    WifiHiddenSsid(String),
    WifiHiddenPass(String),
    WifiPasteHiddenPass,
    WifiHiddenPassPasted(String),
    WifiSubmitHidden,
    WifiShowPass(String, Option<String>),
    WifiPassInput(String),
    WifiPastePass,
    WifiPassPasted(String),
    WifiTogglePassReveal,
    WifiSubmitPass,
    WifiHidePass,
    WifiConnectSaved(String, String),
    WifiConnectOpen(String),
    WifiDisconnect(String, String),
    WifiForget(String, String),
    WifiActionDone(WifiActionResult),

    // Sound
    AudioRefresh,
    AudioLoaded(AudioData),
    AudioSelectSink(String),
    AudioSelectPort(String, String),
    AudioToggleSinkMute,
    AudioSinkVol(u32),
    AudioToggleSourceMute,
    AudioSourceVol(u32),
    AudioAppMute(u32),
    AudioAppVol(u32, u32),
    AudioOpenMixer,

    // Bluetooth
    BtRefresh,
    BtLoaded(BtData),
    BtTogglePower,
    BtScan,
    BtScanDone(BtData),
    BtOpenManager,
    BtPairConnect(String, String),
    BtConnect(String, String),
    BtDisconnect(String, String),
    BtUnpair(String, String),
    BtActionDone(String, Color),

    // Clipboard
    ClipRefresh,
    ClipLoaded(Vec<ClipHistEntry>),
    ClipFolder(String),
    ClipSearch(String),
    ClipToggleAdd,
    ClipAddText(String),
    ClipAddFolder(String),
    ClipSaveNew,
    ClipPinHistory(String, String),
    ClipUnpin(String, String),
    ClipCycleFolder(String, String),
    ClipCopyPinned(String),
    ClipCopyHistory(String, String),
    ClipDeleteHistory(String, String),
    ClipClearHistory,
    ClipOpenCopyQ,
}

struct ControlCenter {
    opened_at: Instant,
    has_focused: bool,
    tab: Tab,

    // Network
    wifi_loading: bool,
    wifi_connecting: Option<String>,
    wifi_nets: Vec<WifiNet>,
    wifi_status: Option<(String, bool)>,
    wifi_portal: bool,
    show_hidden: bool,
    hidden_ssid: String,
    hidden_pass: String,
    pass_target_ssid: Option<String>,
    pass_target_uuid: Option<String>,
    pass_input: String,
    pass_revealed: bool,

    // Sound
    audio_loading: bool,
    audio_data: Option<AudioData>,

    // Bluetooth
    bt_loading: bool,
    bt_scanning: bool,
    bt_data: Option<BtData>,
    bt_status: Option<(String, Color)>,

    // Clipboard
    has_copyq: bool,
    clip_loading: bool,
    clip_store: ClipStore,
    clip_history: Vec<ClipHistEntry>,
    clip_folder: String,
    clip_search: String,
    show_add_clip: bool,
    add_clip_text: String,
    add_clip_folder: String,

    // System
    sampler: SystemSampler,
    sys_snap: SystemSnapshot,
}

impl ControlCenter {
    fn boot(initial: Tab) -> (Self, Task<Message>) {
        let mut sampler = SystemSampler::new();
        let sys_snap = sampler.sample();
        let mut app = Self {
            opened_at: Instant::now(),
            has_focused: false,
            tab: initial,
            wifi_loading: false,
            wifi_connecting: None,
            wifi_nets: Vec::new(),
            wifi_status: None,
            wifi_portal: false,
            show_hidden: false,
            hidden_ssid: String::new(),
            hidden_pass: String::new(),
            pass_target_ssid: None,
            pass_target_uuid: None,
            pass_input: String::new(),
            pass_revealed: false,
            audio_loading: false,
            audio_data: None,
            bt_loading: false,
            bt_scanning: false,
            bt_data: None,
            bt_status: None,
            has_copyq: which("copyq"),
            clip_loading: false,
            clip_store: load_clip_store(),
            clip_history: Vec::new(),
            clip_folder: CLIP_FOLDER_ALL.to_string(),
            clip_search: String::new(),
            show_add_clip: false,
            add_clip_text: String::new(),
            add_clip_folder: CLIP_FOLDER_PINNED.to_string(),
            sampler,
            sys_snap,
        };
        let task = update(&mut app, Message::SwitchTab(initial));
        (app, task)
    }

    fn has_modal_input(&self) -> bool {
        self.pass_target_ssid.is_some() || self.show_hidden || self.show_add_clip
    }
}

fn update(state: &mut ControlCenter, message: Message) -> Task<Message> {
    match message {
        Message::SwitchTab(tab) => {
            state.tab = tab;
            match tab {
                Tab::Network => update(state, Message::WifiRefresh(false)),
                Tab::Audio => update(state, Message::AudioRefresh),
                Tab::Bluetooth => {
                    let t1 = update(state, Message::BtRefresh);
                    if !state.bt_scanning {
                        let t2 = update(state, Message::BtScan);
                        Task::batch([t1, t2])
                    } else {
                        t1
                    }
                }
                Tab::Clipboard => update(state, Message::ClipRefresh),
                Tab::System => {
                    state.sys_snap = state.sampler.sample();
                    Task::none()
                }
            }
        }
        Message::Close => iced::exit(),
        Message::PowerCmd(cmd) => {
            spawn_shell_detached(cmd);
            iced::exit()
        }
        Message::Ipc(cmd) => {
            if let Some(t) = cmd.strip_prefix("switch:") {
                let target = Tab::from_str(t);
                if state.tab == target {
                    iced::exit()
                } else {
                    update(state, Message::SwitchTab(target))
                }
            } else if matches!(cmd.as_str(), "toggle" | "close" | "quit") {
                iced::exit()
            } else {
                Task::none()
            }
        }
        Message::Event(ev) => match ev {
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) => {
                if state.pass_target_ssid.is_some() {
                    update(state, Message::WifiHidePass)
                } else if state.show_hidden {
                    update(state, Message::WifiToggleHidden)
                } else if state.show_add_clip {
                    update(state, Message::ClipToggleAdd)
                } else {
                    iced::exit()
                }
            }
            Event::Window(iced::window::Event::Focused) => {
                state.has_focused = true;
                Task::none()
            }
            Event::Window(iced::window::Event::Unfocused) => {
                if state.has_focused
                    && state.opened_at.elapsed() > Duration::from_millis(350)
                    && !state.has_modal_input()
                {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            _ => Task::none(),
        },
        Message::PasteShortcut => {
            if state.pass_target_ssid.is_some() {
                update(state, Message::WifiPastePass)
            } else if state.show_hidden {
                update(state, Message::WifiPasteHiddenPass)
            } else if state.show_add_clip {
                Task::perform(run_bg(read_clipboard_text), Message::ClipAddPasted)
            } else if state.tab == Tab::Clipboard {
                Task::perform(run_bg(read_clipboard_text), Message::ClipSearchPasted)
            } else {
                Task::none()
            }
        }
        Message::ClipAddPasted(pasted) => {
            if !pasted.is_empty() {
                state.add_clip_text.push_str(&pasted);
            }
            Task::batch([
                operation::focus(Id::new(ADD_CLIP_INPUT_ID)),
                operation::move_cursor_to_end(Id::new(ADD_CLIP_INPUT_ID)),
            ])
        }
        Message::ClipSearchPasted(pasted) => {
            if !pasted.is_empty() {
                state.clip_search.push_str(&pasted);
            }
            Task::batch([
                operation::focus(Id::new(CLIP_SEARCH_INPUT_ID)),
                operation::move_cursor_to_end(Id::new(CLIP_SEARCH_INPUT_ID)),
            ])
        }
        Message::SystemTick => {
            if state.tab == Tab::System {
                state.sys_snap = state.sampler.sample();
            }
            Task::none()
        }

        // ---------------- Wi-Fi ----------------
        Message::WifiRefresh(force) => {
            if state.wifi_loading && !force {
                return Task::none();
            }
            state.wifi_loading = true;
            Task::batch([
                Task::perform(
                    run_bg(move || fetch_wifi_list(force)),
                    Message::WifiLoaded,
                ),
                Task::perform(run_bg(check_portal_state), Message::WifiPortalState),
            ])
        }
        Message::WifiLoaded(nets) => {
            state.wifi_loading = false;
            state.wifi_nets = nets;
            Task::none()
        }
        Message::WifiPortalState(is_portal) => {
            state.wifi_portal = is_portal;
            if is_portal {
                state.wifi_status = Some(("Captive portal detected — click '󰖟 Portal' to log in".into(), false));
            }
            Task::none()
        }
        Message::WifiOpenPortal => {
            spawn_shell_detached(
                "gw=$(ip route show default | awk '/via/{print $3; exit}'); xdg-open \"${gw:+http://$gw}\" || xdg-open http://neverssl.com",
            );
            iced::exit()
        }
        Message::WifiOpenManager => {
            spawn_detached("nm-connection-editor", &[]);
            iced::exit()
        }
        Message::WifiToggleHidden => {
            state.show_hidden = !state.show_hidden;
            if state.show_hidden {
                state.pass_target_ssid = None;
                state.pass_target_uuid = None;
                operation::focus(Id::new(HIDDEN_SSID_INPUT_ID))
            } else {
                Task::none()
            }
        }
        Message::WifiHiddenSsid(s) => {
            state.hidden_ssid = s;
            Task::none()
        }
        Message::WifiHiddenPass(s) => {
            state.hidden_pass = s;
            Task::none()
        }
        Message::WifiPasteHiddenPass => Task::perform(
            run_bg(read_clipboard_text),
            Message::WifiHiddenPassPasted,
        ),
        Message::WifiHiddenPassPasted(pasted) => {
            if !pasted.is_empty() {
                state.hidden_pass.push_str(&pasted);
            }
            Task::batch([
                operation::focus(Id::new(HIDDEN_PASS_INPUT_ID)),
                operation::move_cursor_to_end(Id::new(HIDDEN_PASS_INPUT_ID)),
            ])
        }
        Message::WifiSubmitHidden => {
            if state.wifi_connecting.is_some() {
                return Task::none();
            }
            let ssid = state.hidden_ssid.trim().to_string();
            let pwd = state.hidden_pass.clone();
            if ssid.is_empty() {
                return Task::none();
            }
            state.show_hidden = false;
            state.hidden_ssid.clear();
            state.hidden_pass.clear();
            state.wifi_connecting = Some(ssid.clone());
            state.wifi_status = Some((format!("Connecting to hidden network {ssid}..."), false));
            Task::perform(
                run_bg(move || wifi_connect_new(ssid, pwd, None, true)),
                Message::WifiActionDone,
            )
        }
        Message::WifiShowPass(ssid, uuid) => {
            state.show_hidden = false;
            state.pass_target_ssid = Some(ssid);
            state.pass_target_uuid = uuid;
            state.pass_input.clear();
            state.pass_revealed = false;
            operation::focus(Id::new(WIFI_PASS_INPUT_ID))
        }
        Message::WifiPassInput(s) => {
            state.pass_input = s;
            Task::none()
        }
        Message::WifiPastePass => Task::perform(
            run_bg(read_clipboard_text),
            Message::WifiPassPasted,
        ),
        Message::WifiPassPasted(pasted) => {
            if !pasted.is_empty() {
                state.pass_input.push_str(&pasted);
            }
            Task::batch([
                operation::focus(Id::new(WIFI_PASS_INPUT_ID)),
                operation::move_cursor_to_end(Id::new(WIFI_PASS_INPUT_ID)),
            ])
        }
        Message::WifiTogglePassReveal => {
            state.pass_revealed = !state.pass_revealed;
            operation::focus(Id::new(WIFI_PASS_INPUT_ID))
        }
        Message::WifiHidePass => {
            state.pass_target_ssid = None;
            state.pass_target_uuid = None;
            state.pass_input.clear();
            state.pass_revealed = false;
            Task::none()
        }
        Message::WifiSubmitPass => {
            if state.wifi_connecting.is_some() {
                return Task::none();
            }
            let Some(ssid) = state.pass_target_ssid.clone() else {
                return Task::none();
            };
            let pwd = state.pass_input.clone();
            if pwd.is_empty() {
                state.wifi_status = Some((format!("Please enter the password for {ssid}"), true));
                return operation::focus(Id::new(WIFI_PASS_INPUT_ID));
            }
            let uuid = state.pass_target_uuid.clone();
            state.pass_target_ssid = None;
            state.pass_target_uuid = None;
            state.pass_input.clear();
            state.pass_revealed = false;
            state.wifi_connecting = Some(ssid.clone());
            state.wifi_status = Some((format!("Connecting to {ssid}..."), false));
            Task::perform(
                run_bg(move || wifi_connect_new(ssid, pwd, uuid, false)),
                Message::WifiActionDone,
            )
        }
        Message::WifiConnectSaved(uuid, ssid) => {
            if state.wifi_connecting.is_some() {
                return Task::none();
            }
            state.wifi_connecting = Some(ssid.clone());
            state.wifi_status = Some((format!("Connecting to {ssid}..."), false));
            Task::perform(
                run_bg(move || wifi_connect_saved(uuid, ssid)),
                Message::WifiActionDone,
            )
        }
        Message::WifiConnectOpen(ssid) => {
            if state.wifi_connecting.is_some() {
                return Task::none();
            }
            state.wifi_connecting = Some(ssid.clone());
            state.wifi_status = Some((format!("Connecting to {ssid}..."), false));
            Task::perform(
                run_bg(move || wifi_connect_new(ssid, String::new(), None, false)),
                Message::WifiActionDone,
            )
        }
        Message::WifiDisconnect(uuid, ssid) => {
            state.wifi_status = Some((format!("Disconnecting from {ssid}..."), false));
            Task::perform(
                run_bg(move || {
                    let r = run_capture_timeout(6, "nmcli", &["con", "down", "uuid", &uuid]);
                    WifiActionResult {
                        ok: r.success,
                        msg: if r.success {
                            format!("Disconnected from {ssid}")
                        } else {
                            format!("Error: {}", r.stderr.trim())
                        },
                        connected_ssid: None,
                        is_portal: false,
                        prompt_ssid: None,
                        prompt_uuid: None,
                        refresh: r.success,
                    }
                }),
                Message::WifiActionDone,
            )
        }
        Message::WifiForget(uuid, ssid) => {
            state.wifi_status = Some((format!("Forgetting {ssid}..."), false));
            Task::perform(
                run_bg(move || {
                    let _ = run_capture_timeout(6, "nmcli", &["con", "delete", "uuid", &uuid]);
                    WifiActionResult {
                        ok: true,
                        msg: format!("Forgot {ssid}"),
                        connected_ssid: None,
                        is_portal: false,
                        prompt_ssid: None,
                        prompt_uuid: None,
                        refresh: true,
                    }
                }),
                Message::WifiActionDone,
            )
        }
        Message::WifiActionDone(res) => {
            state.wifi_connecting = None;
            if let Some(ssid) = res.connected_ssid {
                spawn_detached(
                    "notify-send",
                    &["Wi-Fi", &format!("Connected to {ssid}"), "-i", "network-wireless", "-t", "2500"],
                );
                if res.is_portal {
                    state.wifi_portal = true;
                    state.wifi_status = Some((
                        format!("Connected to {ssid} — captive portal detected, click '󰖟 Portal'"),
                        false,
                    ));
                    return update(state, Message::WifiRefresh(false));
                }
                return iced::exit();
            }
            state.wifi_status = Some((res.msg, !res.ok));
            let mut tasks = Vec::new();
            if let Some(ssid) = res.prompt_ssid {
                tasks.push(update(state, Message::WifiShowPass(ssid, res.prompt_uuid)));
            }
            if res.refresh {
                tasks.push(update(state, Message::WifiRefresh(false)));
            }
            Task::batch(tasks)
        }

        // ---------------- Sound ----------------
        Message::AudioRefresh => {
            if state.audio_loading {
                return Task::none();
            }
            state.audio_loading = true;
            Task::perform(run_bg(audio::fetch_audio), Message::AudioLoaded)
        }
        Message::AudioLoaded(data) => {
            state.audio_loading = false;
            state.audio_data = Some(data);
            Task::none()
        }
        Message::AudioSelectSink(name) => Task::perform(
            run_bg(move || {
                let _ = run_capture("pactl", &["set-default-sink", &name]);
                audio::fetch_audio()
            }),
            Message::AudioLoaded,
        ),
        Message::AudioSelectPort(sink, port) => Task::perform(
            run_bg(move || {
                let _ = run_capture("pactl", &["set-sink-port", &sink, &port]);
                audio::fetch_audio()
            }),
            Message::AudioLoaded,
        ),
        Message::AudioToggleSinkMute => Task::perform(
            run_bg(|| {
                let _ = run_capture("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
                audio::fetch_audio()
            }),
            Message::AudioLoaded,
        ),
        Message::AudioSinkVol(val) => {
            if let Some(d) = &mut state.audio_data {
                if let Some(s) = &mut d.active_sink {
                    s.vol = val;
                }
            }
            let arg = format!("{val}%");
            spawn_detached("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &arg]);
            Task::none()
        }
        Message::AudioToggleSourceMute => Task::perform(
            run_bg(|| {
                let _ = run_capture("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]);
                audio::fetch_audio()
            }),
            Message::AudioLoaded,
        ),
        Message::AudioSourceVol(val) => {
            if let Some(d) = &mut state.audio_data {
                if let Some(s) = &mut d.active_source {
                    s.vol = val;
                }
            }
            let arg = format!("{val}%");
            spawn_detached("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &arg]);
            Task::none()
        }
        Message::AudioAppMute(idx) => Task::perform(
            run_bg(move || {
                let idx_s = idx.to_string();
                let _ = run_capture("pactl", &["set-sink-input-mute", &idx_s, "toggle"]);
                audio::fetch_audio()
            }),
            Message::AudioLoaded,
        ),
        Message::AudioAppVol(idx, val) => {
            if let Some(d) = &mut state.audio_data {
                if let Some(st) = d.streams.iter_mut().find(|s| s.index == idx) {
                    st.vol = val;
                }
            }
            let idx_s = idx.to_string();
            let arg = format!("{val}%");
            spawn_detached("pactl", &["set-sink-input-volume", &idx_s, &arg]);
            Task::none()
        }
        Message::AudioOpenMixer => {
            spawn_detached("pavucontrol", &[]);
            iced::exit()
        }

        // ---------------- Bluetooth ----------------
        Message::BtRefresh => {
            if state.bt_loading {
                return Task::none();
            }
            state.bt_loading = true;
            Task::perform(run_bg(fetch_bt_data), Message::BtLoaded)
        }
        Message::BtLoaded(data) => {
            state.bt_loading = false;
            state.bt_data = Some(data);
            Task::none()
        }
        Message::BtTogglePower => {
            let is_on = state.bt_data.as_ref().map(|d| d.powered).unwrap_or(false);
            Task::perform(
                run_bg(move || {
                    if is_on {
                        let _ = run_capture("bluetoothctl", &["power", "off"]);
                        ("Bluetooth turned off".into(), theme::TEXT_MUTED)
                    } else {
                        let _ = run_capture("bluetoothctl", &["power", "on"]);
                        let _ = run_capture("bluetoothctl", &["pairable", "on"]);
                        let _ = run_capture("bluetoothctl", &["discoverable", "on"]);
                        ("Bluetooth turned on".into(), theme::GREEN)
                    }
                }),
                |(m, c)| Message::BtActionDone(m, c),
            )
        }
        Message::BtScan => {
            if state.bt_scanning {
                return Task::none();
            }
            state.bt_scanning = true;
            state.bt_status = Some(("Scanning for visible nearby devices...".into(), theme::PEACH));
            Task::perform(
                run_bg(|| {
                    let _ = run_capture("bluetoothctl", &["power", "on"]);
                    let _ = run_capture("bluetoothctl", &["pairable", "on"]);
                    let _ = run_capture("bluetoothctl", &["discoverable", "on"]);
                    let _ = run_capture("bluetoothctl", &["--timeout", "6", "scan", "on"]);
                    fetch_bt_data()
                }),
                Message::BtScanDone,
            )
        }
        Message::BtScanDone(data) => {
            state.bt_scanning = false;
            state.bt_data = Some(data);
            state.bt_status = Some(("Scan complete".into(), theme::TEXT_MUTED));
            Task::none()
        }
        Message::BtOpenManager => {
            spawn_detached("kitty", &["--app-id=floating-term", "--", "bluetoothctl"]);
            iced::exit()
        }
        Message::BtPairConnect(mac, name) => {
            state.bt_status = Some((format!("Pairing with {name}..."), theme::PEACH));
            Task::perform(
                run_bg(move || {
                    let _ = run_capture("bluetoothctl", &["pairable", "on"]);
                    let _ = run_capture("bluetoothctl", &["pair", &mac]);
                    let _ = run_capture("bluetoothctl", &["trust", &mac]);
                    let c = run_capture("bluetoothctl", &["connect", &mac]);
                    if c.success || c.stdout.contains("Connection successful") {
                        spawn_detached("notify-send", &["Bluetooth", &format!("Connected to {name}")]);
                        (format!("Connected to {name}!"), theme::GREEN)
                    } else {
                        let err = c.stderr.trim().lines().next().or_else(|| c.stdout.trim().lines().next()).unwrap_or("Pairing failed");
                        (format!("Error: {err} (Use Manager if PIN needed)"), theme::RED)
                    }
                }),
                |(m, c)| Message::BtActionDone(m, c),
            )
        }
        Message::BtConnect(mac, name) => {
            state.bt_status = Some((format!("Connecting to {name}..."), theme::PEACH));
            Task::perform(
                run_bg(move || {
                    let c = run_capture("bluetoothctl", &["connect", &mac]);
                    if c.success || c.stdout.contains("successful") {
                        (format!("Connected to {name}!"), theme::GREEN)
                    } else {
                        let err = c.stderr.trim().lines().next().or_else(|| c.stdout.trim().lines().next()).unwrap_or("Connection failed");
                        (format!("Error: {err}"), theme::RED)
                    }
                }),
                |(m, c)| Message::BtActionDone(m, c),
            )
        }
        Message::BtDisconnect(mac, name) => {
            state.bt_status = Some((format!("Disconnecting from {name}..."), theme::PEACH));
            Task::perform(
                run_bg(move || {
                    let _ = run_capture("bluetoothctl", &["disconnect", &mac]);
                    (format!("Disconnected from {name}"), theme::TEXT_MUTED)
                }),
                |(m, c)| Message::BtActionDone(m, c),
            )
        }
        Message::BtUnpair(mac, name) => {
            state.bt_status = Some((format!("Forgetting {name}..."), theme::PEACH));
            Task::perform(
                run_bg(move || {
                    let _ = run_capture("bluetoothctl", &["remove", &mac]);
                    (format!("Forgot {name}"), theme::TEXT_MUTED)
                }),
                |(m, c)| Message::BtActionDone(m, c),
            )
        }
        Message::BtActionDone(msg, col) => {
            state.bt_status = Some((msg, col));
            update(state, Message::BtRefresh)
        }

        // ---------------- Clipboard ----------------
        Message::ClipRefresh => {
            if state.clip_loading {
                return Task::none();
            }
            state.clip_loading = true;
            state.clip_store = load_clip_store();
            Task::perform(run_bg(fetch_cliphist), Message::ClipLoaded)
        }
        Message::ClipLoaded(items) => {
            state.clip_loading = false;
            state.clip_history = items;
            Task::none()
        }
        Message::ClipFolder(f) => {
            state.clip_folder = f;
            Task::none()
        }
        Message::ClipSearch(q) => {
            state.clip_search = q;
            Task::none()
        }
        Message::ClipToggleAdd => {
            state.show_add_clip = !state.show_add_clip;
            if state.show_add_clip {
                operation::focus(Id::new(ADD_CLIP_INPUT_ID))
            } else {
                Task::none()
            }
        }
        Message::ClipAddText(s) => {
            state.add_clip_text = s;
            Task::none()
        }
        Message::ClipAddFolder(f) => {
            state.add_clip_folder = f;
            Task::none()
        }
        Message::ClipSaveNew => {
            let txt = state.add_clip_text.trim().to_string();
            if txt.is_empty() {
                return Task::none();
            }
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let id = uuid::Uuid::new_v4().to_string()[..8].to_string();
            let folder = state.add_clip_folder.clone();
            state.clip_store.pinned.insert(
                0,
                PinnedClip {
                    id,
                    text: txt.clone(),
                    folder: folder.clone(),
                    timestamp: ts,
                },
            );
            save_clip_store(&state.clip_store);
            let _ = run_with_stdin("wl-copy", &[], txt.as_bytes());
            spawn_detached("notify-send", &["Clipboard", &format!("Saved & copied to {folder}")]);
            state.add_clip_text.clear();
            state.show_add_clip = false;
            Task::none()
        }
        Message::ClipPinHistory(cid, preview) => {
            let full = run_capture_bytes("cliphist", &["decode", &cid])
                .map(|b| String::from_utf8_lossy(&b).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or(preview);
            let mut folder = normalize_clip_folder(&state.clip_folder);
            if folder == CLIP_FOLDER_ALL {
                folder = CLIP_FOLDER_PINNED.to_string();
            }
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let id = uuid::Uuid::new_v4().to_string()[..8].to_string();
            state.clip_store.pinned.insert(
                0,
                PinnedClip {
                    id,
                    text: full,
                    folder: folder.clone(),
                    timestamp: ts,
                },
            );
            save_clip_store(&state.clip_store);
            spawn_detached("notify-send", &["Clipboard", &format!("Pinned to {folder}"), "-t", "1500"]);
            Task::none()
        }
        Message::ClipUnpin(id, txt) => {
            if !id.is_empty() {
                state.clip_store.pinned.retain(|p| p.id != id);
            } else {
                state.clip_store.pinned.retain(|p| p.text != txt);
            }
            save_clip_store(&state.clip_store);
            spawn_detached("notify-send", &["Clipboard", "Unpinned item"]);
            Task::none()
        }
        Message::ClipCycleFolder(id, txt) => {
            if let Some(p) = state
                .clip_store
                .pinned
                .iter_mut()
                .find(|p| (!id.is_empty() && p.id == id) || p.text == txt)
            {
                let curr = normalize_clip_folder(&p.folder);
                let idx = CLIP_TARGET_FOLDERS
                    .iter()
                    .position(|f| *f == curr)
                    .map(|i| (i + 1) % CLIP_TARGET_FOLDERS.len())
                    .unwrap_or(0);
                p.folder = CLIP_TARGET_FOLDERS[idx].to_string();
                spawn_detached("notify-send", &["Clipboard", &format!("Moved to {}", p.folder)]);
            }
            save_clip_store(&state.clip_store);
            Task::none()
        }
        Message::ClipCopyPinned(txt) => {
            let _ = run_with_stdin("wl-copy", &[], txt.as_bytes());
            spawn_detached("notify-send", &["Clipboard", "Copied to clipboard!", "-t", "1500"]);
            iced::exit()
        }
        Message::ClipCopyHistory(cid, preview) => {
            let data = run_capture_bytes("cliphist", &["decode", &cid])
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| preview.into_bytes());
            let _ = run_with_stdin("wl-copy", &[], &data);
            spawn_detached("notify-send", &["Clipboard", "Copied to clipboard!", "-t", "1500"]);
            iced::exit()
        }
        Message::ClipDeleteHistory(cid, preview) => {
            let line = format!("{cid}\t{preview}\n");
            let _ = run_with_stdin("cliphist", &["delete"], line.as_bytes());
            update(state, Message::ClipRefresh)
        }
        Message::ClipClearHistory => {
            let _ = run_capture("cliphist", &["wipe"]);
            spawn_detached("notify-send", &["Clipboard", "History cleared (pins preserved)"]);
            update(state, Message::ClipRefresh)
        }
        Message::ClipOpenCopyQ => {
            spawn_detached("copyq", &["toggle"]);
            iced::exit()
        }
        _ => Task::none(),
    }
}

// ---------------- Views ----------------

fn view(state: &ControlCenter) -> Element<'_, Message> {
    let tab_defs = [
        (Tab::Network, "󰤨  Wi-Fi"),
        (Tab::Audio, "󰕾  Sound"),
        (Tab::Bluetooth, "󰂯  BT"),
        (Tab::Clipboard, "󰅍  Clips"),
        (Tab::System, "󰘚  System"),
    ];
    let mut nav = row![].spacing(4);
    for (t, lbl) in tab_defs {
        nav = nav.push(
            button(container(text(lbl).size(11)).center_x(Length::Fill))
                .width(Length::Fill)
                .padding([6, 4])
                .style(theme::tab_btn(state.tab == t))
                .on_press(Message::SwitchTab(t)),
        );
    }
    nav = nav.push(
        button(text("✕").size(11))
            .style(theme::action_btn)
            .padding([6, 9])
            .on_press(Message::Close),
    );

    let body: Element<'_, Message> = match state.tab {
        Tab::Network => view_network(state),
        Tab::Audio => view_audio(state),
        Tab::Bluetooth => view_bluetooth(state),
        Tab::Clipboard => view_clipboard(state),
        Tab::System => view_system(state),
    };

    let power_strip = row![
        power_button("󰌾  Lock", "swaylock -f"),
        power_button("󰍃  Logout", "swaymsg exit"),
        power_button("󰤄  Sleep", "systemctl suspend"),
        power_button("󰜉  Reboot", "systemctl reboot"),
        power_button("󰐥  Power", "systemctl poweroff"),
    ]
    .spacing(6);

    let sep = container(Space::new().height(1))
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(theme::BG_BTN_ACTIVE.into()),
            ..Default::default()
        });

    let panel = container(
        column![
            nav,
            container(body).width(Length::Fill).height(Length::Fill),
            sep,
            power_strip,
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Length::Fixed(394.0))
    .height(Length::Fixed(480.0))
    .style(theme::panel_right_style);

    theme::backdrop(
        panel,
        iced::alignment::Horizontal::Right,
        0.0,
        Message::Close,
        Message::Noop,
    )
}

fn power_button<'a>(label: &'a str, cmd: &'static str) -> Element<'a, Message> {
    button(container(text(label).size(10)).center_x(Length::Fill))
        .width(Length::Fill)
        .padding([7, 4])
        .style(theme::power_btn)
        .on_press(Message::PowerCmd(cmd))
        .into()
}

fn view_network(state: &ControlCenter) -> Element<'_, Message> {
    let header = row![
        text("Wi-Fi").size(13).color(theme::TEXT_WHITE).width(Length::Fill),
        button(text("󰖟  Portal").size(11))
            .style(if state.wifi_portal { theme::primary_btn } else { theme::action_btn })
            .padding([4, 8])
            .on_press(Message::WifiOpenPortal),
        button(text("󰒓  Manager").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::WifiOpenManager),
        button(text("󰛐  Hidden").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::WifiToggleHidden),
        button(text("󰑐  Scan").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::WifiRefresh(true)),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let mut col = column![header].spacing(8);

    if let Some((msg, is_err)) = &state.wifi_status {
        col = col.push(
            text(msg)
                .size(11)
                .color(if *is_err { theme::RED } else { theme::GREEN }),
        );
    }

    if state.show_hidden {
        let card = container(
            column![
                text("Connect to Hidden Network").size(12).color(theme::TEXT_WHITE),
                text_input("Network Name (SSID)", &state.hidden_ssid)
                    .id(Id::new(HIDDEN_SSID_INPUT_ID))
                    .on_input(Message::WifiHiddenSsid)
                    .style(theme::input_style)
                    .padding(6)
                    .size(11),
                row![
                    text_input("Password (leave blank if open)", &state.hidden_pass)
                        .id(Id::new(HIDDEN_PASS_INPUT_ID))
                        .secure(!state.pass_revealed)
                        .on_input(Message::WifiHiddenPass)
                        .on_submit(Message::WifiSubmitHidden)
                        .style(theme::input_style)
                        .padding(6)
                        .size(11),
                    button(text("󰆏").size(11))
                        .style(theme::action_btn)
                        .padding([6, 8])
                        .on_press(Message::WifiPasteHiddenPass),
                    button(text(if state.pass_revealed { "󰈉" } else { "󰈈" }).size(11))
                        .style(theme::action_btn)
                        .padding([6, 8])
                        .on_press(Message::WifiTogglePassReveal),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                row![
                    button(container(text("Connect").size(11)).center_x(Length::Fill))
                        .width(Length::Fill)
                        .style(theme::primary_btn)
                        .padding([5, 8])
                        .on_press(Message::WifiSubmitHidden),
                    button(text("Cancel").size(11))
                        .style(theme::action_btn)
                        .padding([5, 10])
                        .on_press(Message::WifiToggleHidden),
                ]
                .spacing(6),
            ]
            .spacing(6),
        )
        .padding([8, 10])
        .width(Length::Fill)
        .style(theme::card_style);
        col = col.push(card);
    }

    if let Some(target) = &state.pass_target_ssid {
        let card = container(
            column![
                text(format!("Password for {target}")).size(12).color(theme::TEXT_WHITE),
                row![
                    text_input("Wi-Fi Password", &state.pass_input)
                        .id(Id::new(WIFI_PASS_INPUT_ID))
                        .secure(!state.pass_revealed)
                        .on_input(Message::WifiPassInput)
                        .on_submit(Message::WifiSubmitPass)
                        .style(theme::input_style)
                        .padding(6)
                        .size(11),
                    button(text("󰆏").size(11))
                        .style(theme::action_btn)
                        .padding([6, 8])
                        .on_press(Message::WifiPastePass),
                    button(text(if state.pass_revealed { "󰈉" } else { "󰈈" }).size(11))
                        .style(theme::action_btn)
                        .padding([6, 8])
                        .on_press(Message::WifiTogglePassReveal),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                row![
                    button(container(text("Connect").size(11)).center_x(Length::Fill))
                        .width(Length::Fill)
                        .style(theme::primary_btn)
                        .padding([5, 8])
                        .on_press(Message::WifiSubmitPass),
                    button(text("Cancel").size(11))
                        .style(theme::action_btn)
                        .padding([5, 10])
                        .on_press(Message::WifiHidePass),
                ]
                .spacing(6),
            ]
            .spacing(6),
        )
        .padding([8, 10])
        .width(Length::Fill)
        .style(theme::card_style);
        col = col.push(card);
    }

    let mut list = column![].spacing(6);
    if state.wifi_loading && state.wifi_nets.is_empty() {
        list = list.push(
            container(text("Scanning networks...").size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        );
    } else if state.wifi_nets.is_empty() {
        list = list.push(
            container(text("No Wi-Fi networks found.\nClick Scan to retry.").size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        );
    } else {
        for net in &state.wifi_nets {
            let mut tags = Vec::new();
            if net.in_use {
                tags.push("● Connected".to_string());
            } else if net.saved_uuid.is_some() {
                tags.push("Saved".to_string());
            }
            tags.push(format!("{}%", net.signal));
            tags.push(if net.security.is_empty() { "Open".into() } else { net.security.clone() });

            let title = if net.in_use {
                format!("{}  (Connected)", net.ssid)
            } else {
                net.ssid.clone()
            };

            let info = column![
                text(title).size(12).color(theme::TEXT_WHITE),
                text(tags.join(" | ")).size(10).color(theme::TEXT_SUB),
            ]
            .spacing(2)
            .width(Length::Fill);

            let mut btns = row![].spacing(4).align_y(Alignment::Center);
            let is_busy = state.wifi_connecting.is_some();
            if net.in_use {
                btns = btns.push(text("󰄬  Active").size(10).color(theme::GREEN));
                if let Some(u) = &net.saved_uuid {
                    btns = btns.push(
                        button(text("Disconnect").size(10))
                            .style(theme::danger_btn)
                            .padding([4, 8])
                            .on_press_maybe(if is_busy { None } else { Some(Message::WifiDisconnect(u.clone(), net.ssid.clone())) }),
                    );
                }
            } else if let Some(u) = &net.saved_uuid {
                let lbl = if state.wifi_connecting.as_deref() == Some(net.ssid.as_str()) {
                    "Connecting..."
                } else {
                    "Connect"
                };
                btns = btns.push(
                    button(text(lbl).size(10))
                        .style(theme::primary_btn)
                        .padding([4, 8])
                        .on_press_maybe(if is_busy { None } else { Some(Message::WifiConnectSaved(u.clone(), net.ssid.clone())) }),
                );
                btns = btns.push(
                    button(text("Forget").size(10))
                        .style(theme::action_btn)
                        .padding([4, 8])
                        .on_press_maybe(if is_busy { None } else { Some(Message::WifiForget(u.clone(), net.ssid.clone())) }),
                );
            } else if net.security.is_empty() || net.security == "--" {
                let lbl = if state.wifi_connecting.as_deref() == Some(net.ssid.as_str()) {
                    "Connecting..."
                } else {
                    "Connect"
                };
                btns = btns.push(
                    button(text(lbl).size(10))
                        .style(theme::primary_btn)
                        .padding([4, 8])
                        .on_press_maybe(if is_busy { None } else { Some(Message::WifiConnectOpen(net.ssid.clone())) }),
                );
            } else {
                let lbl = if state.wifi_connecting.as_deref() == Some(net.ssid.as_str()) {
                    "Connecting..."
                } else {
                    "Connect"
                };
                btns = btns.push(
                    button(text(lbl).size(10))
                        .style(theme::primary_btn)
                        .padding([4, 8])
                        .on_press_maybe(if is_busy { None } else { Some(Message::WifiShowPass(net.ssid.clone(), None)) }),
                );
            }

            let card = container(row![info, btns].spacing(6).align_y(Alignment::Center))
                .padding([8, 10])
                .width(Length::Fill)
                .style(if net.in_use {
                    theme::card_connected_style
                } else {
                    theme::card_style
                });
            list = list.push(card);
        }
    }

    col.push(scrollable(list).height(Length::Fill)).into()
}

fn view_audio(state: &ControlCenter) -> Element<'_, Message> {
    let header = row![
        text("Sound").size(13).color(theme::TEXT_WHITE).width(Length::Fill),
        button(text("Mixer").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::AudioOpenMixer),
        button(text("󰑐").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::AudioRefresh),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let Some(data) = &state.audio_data else {
        let placeholder = if state.audio_loading {
            "Loading audio..."
        } else {
            "Audio unavailable"
        };
        return column![
            header,
            container(text(placeholder).size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        ]
        .spacing(8)
        .into();
    };

    // Master output card
    let (out_name, out_port, out_muted, out_vol) = match &data.active_sink {
        Some(s) => (s.desc.as_str(), s.port_desc.as_str(), s.muted, s.vol),
        None => ("Output", "", false, 0),
    };
    let mut out_col = column![
        row![
            text(out_name).size(12).color(theme::TEXT_WHITE).width(Length::Fill),
            text(out_port).size(10).color(theme::TEXT_MUTED),
        ]
        .spacing(6),
        row![
            button(text(if out_muted { "󰝟" } else { "󰕾" }).size(13))
                .style(theme::mute_btn(out_muted))
                .padding([4, 8])
                .on_press(Message::AudioToggleSinkMute),
            slider(0..=100, out_vol, Message::AudioSinkVol)
                .style(theme::slider_style(if out_muted {
                    theme::TEXT_DIM
                } else {
                    theme::TEXT_WHITE
                })),
            text(format!("{out_vol}%"))
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::TEXT_LIGHT)
                .width(36),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if data.sinks.len() > 1 {
        for chunk in data.sinks.chunks(2) {
            let mut s_row = row![].spacing(6);
            for s in chunk {
                let active = s.name == data.default_sink;
                let short = audio::truncate_chars(&s.short_label, 18);
                s_row = s_row.push(
                    button(container(text(short).size(10)).center_x(Length::Fill))
                        .width(Length::Fill)
                        .padding([4, 6])
                        .style(theme::mode_btn(active))
                        .on_press(Message::AudioSelectSink(s.name.clone())),
                );
            }
            out_col = out_col.push(s_row);
        }
    }

    if let Some(active_sink) = &data.active_sink {
        if active_sink.available_ports.len() > 1 {
            let mut p_row = row![].spacing(6);
            for p in &active_sink.available_ports {
                let is_active = p.name == active_sink.active_port;
                let short = audio::truncate_chars(&p.desc, 16);
                p_row = p_row.push(
                    button(container(text(short).size(10)).center_x(Length::Fill))
                        .width(Length::Fill)
                        .padding([3, 6])
                        .style(theme::mode_btn(is_active))
                        .on_press(Message::AudioSelectPort(
                            active_sink.name.clone(),
                            p.name.clone(),
                        )),
                );
            }
            out_col = out_col.push(p_row);
        }
    }

    let out_card = container(out_col)
        .padding([8, 10])
        .width(Length::Fill)
        .style(theme::card_style);

    // Microphone card
    let (mic_name, mic_muted, mic_vol) = match &data.active_source {
        Some(s) => (s.desc.as_str(), s.muted, s.vol),
        None => ("Microphone", false, 0),
    };
    let mic_card = container(
        column![
            text(mic_name).size(12).color(theme::TEXT_WHITE),
            row![
                button(text(if mic_muted { "󰍭" } else { "󰍬" }).size(13))
                    .style(theme::mute_btn(mic_muted))
                    .padding([4, 8])
                    .on_press(Message::AudioToggleSourceMute),
                slider(0..=100, mic_vol, Message::AudioSourceVol)
                    .style(theme::slider_style(if mic_muted {
                        theme::TEXT_DIM
                    } else {
                        theme::TEXT_WHITE
                    })),
                text(format!("{mic_vol}%"))
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_LIGHT)
                    .width(36),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    // Per-app streams
    let mut apps_list = column![].spacing(6);
    if data.streams.is_empty() {
        apps_list = apps_list.push(
            container(
                text("No applications currently playing audio")
                    .size(11)
                    .color(theme::TEXT_MUTED),
            )
            .width(Length::Fill)
            .padding([14, 0])
            .center_x(Length::Fill),
        );
    } else {
        for st in &data.streams {
            let idx = st.index;
            let mut title_row =
                row![text(&st.app_name).size(12).color(theme::TEXT_WHITE)].spacing(6);
            if !st.media_name.is_empty() && st.media_name != st.app_name {
                let short_med = format!("— {}", audio::truncate_chars(&st.media_name, 26));
                title_row = title_row.push(text(short_med).size(10).color(theme::TEXT_MUTED));
            }
            let app_row = container(
                column![
                    title_row,
                    row![
                        button(text(if st.muted { "󰝟" } else { "󰕾" }).size(13))
                            .style(theme::mute_btn(st.muted))
                            .padding([4, 8])
                            .on_press(Message::AudioAppMute(idx)),
                        slider(0..=100, st.vol, move |v| Message::AudioAppVol(idx, v))
                            .style(theme::slider_style(if st.muted {
                                theme::TEXT_DIM
                            } else {
                                theme::TEXT_WHITE
                            })),
                        text(format!("{}%", st.vol))
                            .size(11)
                            .font(theme::FONT_MONO)
                            .color(theme::TEXT_LIGHT)
                            .width(36),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(4),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_alt_style);
            apps_list = apps_list.push(app_row);
        }
    }

    let apps_card = container(
        column![
            text("APPLICATIONS").size(10).color(theme::TEXT_MUTED),
            apps_list,
        ]
        .spacing(6),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    let body = column![out_card, mic_card, apps_card].spacing(8);

    column![header, scrollable(body).height(Length::Fill)]
        .spacing(8)
        .into()
}

fn view_bluetooth(state: &ControlCenter) -> Element<'_, Message> {
    let powered = state.bt_data.as_ref().map(|d| d.powered).unwrap_or(false);
    let header = row![
        text("Bluetooth").size(13).color(theme::TEXT_WHITE).width(Length::Fill),
        button(text(if powered { "󰂯  On" } else { "󰂲  Off" }).size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::BtTogglePower),
        button(text(if state.bt_scanning { "󰑐  Scanning..." } else { "󰑐  Scan" }).size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press_maybe(if state.bt_scanning { None } else { Some(Message::BtScan) }),
        button(text("󰒓  Manager").size(11))
            .style(theme::action_btn)
            .padding([4, 8])
            .on_press(Message::BtOpenManager),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let mut col = column![header].spacing(8);
    if let Some((msg, color)) = &state.bt_status {
        col = col.push(text(msg).size(11).color(*color));
    }

    let mut list = column![].spacing(6);
    if state.bt_loading && state.bt_data.is_none() {
        list = list.push(
            container(text("Checking devices...").size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        );
    } else if let Some(d) = &state.bt_data {
        if !d.powered {
            list = list.push(
                container(
                    column![
                        text("Bluetooth is Turned Off").size(13).color(theme::TEXT_WHITE),
                        button(text("Turn On Bluetooth").size(11))
                            .style(theme::primary_btn)
                            .padding([6, 12])
                            .on_press(Message::BtTogglePower),
                    ]
                    .spacing(10)
                    .align_x(Alignment::Center),
                )
                .padding(16)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .style(theme::card_style),
            );
        } else {
            if !d.paired.is_empty() {
                list = list.push(text("PAIRED DEVICES").size(10).color(theme::TEXT_MUTED));
                for dev in &d.paired {
                    let sub = if dev.connected {
                        "● Connected".to_string()
                    } else {
                        dev.mac.clone()
                    };
                    let mut btns = row![].spacing(4);
                    if dev.connected {
                        btns = btns.push(
                            button(text("Disconnect").size(10))
                                .style(theme::danger_btn)
                                .padding([4, 8])
                                .on_press(Message::BtDisconnect(dev.mac.clone(), dev.name.clone())),
                        );
                    } else {
                        btns = btns.push(
                            button(text("Connect").size(10))
                                .style(theme::primary_btn)
                                .padding([4, 8])
                                .on_press(Message::BtConnect(dev.mac.clone(), dev.name.clone())),
                        );
                    }
                    btns = btns.push(
                        button(text("Forget").size(10))
                            .style(theme::action_btn)
                            .padding([4, 8])
                            .on_press(Message::BtUnpair(dev.mac.clone(), dev.name.clone())),
                    );

                    list = list.push(
                        container(
                            row![
                                text(dev.icon).size(14).color(theme::TEXT_WHITE),
                                column![
                                    text(&dev.name).size(12).color(theme::TEXT_WHITE),
                                    text(sub).size(10).color(if dev.connected { theme::GREEN } else { theme::TEXT_SUB }),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                btns,
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .padding([8, 10])
                        .width(Length::Fill)
                        .style(if dev.connected {
                            theme::card_connected_style
                        } else {
                            theme::card_style
                        }),
                    );
                }
            }

            if !d.nearby.is_empty() {
                list = list.push(
                    text(format!("NEARBY VISIBLE DEVICES ({})", d.nearby.len()))
                        .size(10)
                        .color(theme::TEXT_MUTED),
                );
                for dev in d.nearby.iter().take(30) {
                    let disp = if dev.name.len() > 22 {
                        format!("{}...", &dev.name[..20])
                    } else {
                        dev.name.clone()
                    };
                    list = list.push(
                        container(
                            row![
                                text(dev.icon).size(14).color(theme::TEXT_WHITE),
                                column![
                                    text(disp).size(12).color(theme::TEXT_WHITE),
                                    text(&dev.mac).size(10).font(theme::FONT_MONO).color(theme::TEXT_DIM),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                button(text("Pair & Connect").size(10))
                                    .style(theme::primary_btn)
                                    .padding([4, 8])
                                    .on_press(Message::BtPairConnect(dev.mac.clone(), dev.name.clone())),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .padding([8, 10])
                        .width(Length::Fill)
                        .style(theme::card_style),
                    );
                }
            }

            if d.paired.is_empty() && d.nearby.is_empty() {
                list = list.push(
                    container(
                        column![
                            text("No devices discovered yet.").size(11).color(theme::TEXT_MUTED),
                            button(text("󰑐  Start Scan").size(11))
                                .style(theme::primary_btn)
                                .padding([5, 12])
                                .on_press(Message::BtScan),
                        ]
                        .spacing(8)
                        .align_x(Alignment::Center),
                    )
                    .padding([20, 0])
                    .center_x(Length::Fill),
                );
            }
        }
    }

    col.push(scrollable(list).height(Length::Fill)).into()
}

fn view_clipboard(state: &ControlCenter) -> Element<'_, Message> {
    let mut header = row![text("Clipboard").size(13).color(theme::TEXT_WHITE).width(Length::Fill)]
        .spacing(5)
        .align_y(Alignment::Center);
    if state.has_copyq {
        header = header.push(
            button(text("󰝍  CopyQ").size(11))
                .style(theme::action_btn)
                .padding([4, 8])
                .on_press(Message::ClipOpenCopyQ),
        );
    }
    header = header
        .push(
            button(text("󰐕  Add").size(11))
                .style(theme::action_btn)
                .padding([4, 8])
                .on_press(Message::ClipToggleAdd),
        )
        .push(
            button(text("󰆴  Clear").size(11))
                .style(theme::action_btn)
                .padding([4, 8])
                .on_press(Message::ClipClearHistory),
        );

    let mut folders = row![].spacing(4);
    for &f in CLIP_FOLDERS {
        folders = folders.push(
            button(container(text(f).size(10)).center_x(Length::Fill))
                .width(Length::Fill)
                .padding([3, 6])
                .style(theme::folder_btn(state.clip_folder == f))
                .on_press(Message::ClipFolder(f.to_string())),
        );
    }

    let mut col = column![header, folders].spacing(8);

    if state.show_add_clip {
        let mut target_row = row![].spacing(4);
        for &f in CLIP_TARGET_FOLDERS {
            target_row = target_row.push(
                button(container(text(f).size(10)).center_x(Length::Fill))
                    .width(Length::Fill)
                    .padding([3, 6])
                    .style(theme::folder_btn(state.add_clip_folder == f))
                    .on_press(Message::ClipAddFolder(f.to_string())),
            );
        }
        col = col.push(
            container(
                column![
                    text("󰎤  New Note / Snippet").size(12).color(theme::TEXT_WHITE),
                    text_input("Type note or snippet...", &state.add_clip_text)
                        .id(Id::new(ADD_CLIP_INPUT_ID))
                        .on_input(Message::ClipAddText)
                        .on_submit(Message::ClipSaveNew)
                        .style(theme::input_style)
                        .padding(6)
                        .size(11),
                    target_row,
                    row![
                        button(container(text("󰐃  Save & Pin").size(11)).center_x(Length::Fill))
                            .width(Length::Fill)
                            .style(theme::primary_btn)
                            .padding([5, 8])
                            .on_press(Message::ClipSaveNew),
                        button(text("Cancel").size(11))
                            .style(theme::action_btn)
                            .padding([5, 10])
                            .on_press(Message::ClipToggleAdd),
                    ]
                    .spacing(6),
                ]
                .spacing(6),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_style),
        );
    }

    col = col.push(
        text_input("󰍉  Search clipboard & pins...", &state.clip_search)
            .id(Id::new(CLIP_SEARCH_INPUT_ID))
            .on_input(Message::ClipSearch)
            .style(theme::input_style)
            .padding(6)
            .size(11),
    );

    let q = state.clip_search.trim().to_lowercase();
    let pinned_texts: HashSet<&str> = state
        .clip_store
        .pinned
        .iter()
        .map(|p| p.text.trim())
        .collect();

    let mut list = column![].spacing(6);
    let mut shown = 0usize;

    let include_pinned = |p: &PinnedClip| -> bool {
        let f = normalize_clip_folder(&p.folder);
        let folder_ok = state.clip_folder == CLIP_FOLDER_ALL
            || state.clip_folder == CLIP_FOLDER_PINNED
            || f == state.clip_folder;
        folder_ok && (q.is_empty() || p.text.to_lowercase().contains(&q))
    };

    for p in state.clip_store.pinned.iter().filter(|p| include_pinned(p)) {
        if shown >= 35 {
            break;
        }
        shown += 1;
        let folder = normalize_clip_folder(&p.folder);
        let preview = p.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let short = if preview.chars().count() > 26 {
            format!("{}…", preview.chars().take(25).collect::<String>())
        } else {
            preview
        };
        list = list.push(
            container(
                row![
                    button(text("󰐃").size(11))
                        .style(theme::pin_btn(true))
                        .padding([3, 6])
                        .on_press(Message::ClipUnpin(p.id.clone(), p.text.clone())),
                    button(text(folder).size(9))
                        .style(theme::folder_pill_btn)
                        .padding([2, 6])
                        .on_press(Message::ClipCycleFolder(p.id.clone(), p.text.clone())),
                    button(text(short).size(11).color(theme::TEXT_WHITE))
                        .style(|_, _| button::Style {
                            background: None,
                            text_color: theme::TEXT_WHITE,
                            ..Default::default()
                        })
                        .width(Length::Fill)
                        .padding([2, 4])
                        .on_press(Message::ClipCopyPinned(p.text.clone())),
                    button(text("󰆏").size(10))
                        .style(theme::primary_btn)
                        .padding([4, 7])
                        .on_press(Message::ClipCopyPinned(p.text.clone())),
                    button(text("󰅖").size(10))
                        .style(theme::action_btn)
                        .padding([4, 7])
                        .on_press(Message::ClipUnpin(p.id.clone(), p.text.clone())),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(theme::card_pinned_style),
        );
    }

    if state.clip_folder == CLIP_FOLDER_ALL {
        for entry in &state.clip_history {
            if shown >= 35 {
                break;
            }
            let cid = &entry.id;
            let preview = &entry.preview;
            if pinned_texts.contains(preview.trim()) {
                continue;
            }
            if !q.is_empty() && !preview.to_lowercase().contains(&q) {
                continue;
            }
            shown += 1;

            if let Some(handle) = &entry.image {
                let meta = entry
                    .image_label
                    .as_deref()
                    .unwrap_or("Image");
                let thumb = container(
                    image(handle.clone())
                        .width(Length::Fill)
                        .height(124)
                        .content_fit(ContentFit::Contain),
                )
                .width(Length::Fill)
                .center_x(Length::Fill)
                .padding(2)
                .style(|_| container::Style {
                    background: Some(theme::BG_PANEL.into()),
                    border: iced::Border {
                        color: theme::BORDER_ACTIVE,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });

                let thumb_btn = button(thumb)
                    .style(|_, _| button::Style {
                        background: None,
                        text_color: theme::TEXT_WHITE,
                        ..Default::default()
                    })
                    .width(Length::Fill)
                    .padding(0)
                    .on_press(Message::ClipCopyHistory(cid.clone(), preview.clone()));

                let top_row = row![
                    text(format!("󰋩  {meta}"))
                        .size(10)
                        .color(theme::TEXT_MUTED)
                        .width(Length::Fill),
                    button(text("󰆏").size(10))
                        .style(theme::primary_btn)
                        .padding([3, 7])
                        .on_press(Message::ClipCopyHistory(cid.clone(), preview.clone())),
                    button(text("󰅖").size(10))
                        .style(theme::action_btn)
                        .padding([3, 7])
                        .on_press(Message::ClipDeleteHistory(cid.clone(), preview.clone())),
                ]
                .spacing(5)
                .align_y(Alignment::Center);

                list = list.push(
                    container(column![top_row, thumb_btn].spacing(6))
                        .padding([6, 8])
                        .width(Length::Fill)
                        .style(theme::card_style),
                );
                continue;
            }

            let trimmed = preview.trim();
            let glyph = if trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("www.") {
                "󰌷"
            } else if ["def ", "const ", "var ", "sudo ", "curl ", "git ", "npm ", "#!/", "{", "};"]
                .iter()
                .any(|k| trimmed.contains(k))
            {
                "󰅩"
            } else if trimmed.starts_with('/') || trimmed.starts_with("~/") || trimmed.starts_with("./") {
                "󰉋"
            } else if (trimmed.starts_with('#') || trimmed.starts_with("rgb(") || trimmed.starts_with("rgba("))
                && trimmed.split_whitespace().next().map(|s| s.len() <= 9).unwrap_or(false)
            {
                "󰏘"
            } else {
                "󰝍"
            };
            let clean = preview.split_whitespace().collect::<Vec<_>>().join(" ");
            let short = if clean.chars().count() > 28 {
                format!("{}…", clean.chars().take(27).collect::<String>())
            } else {
                clean
            };

            list = list.push(
                container(
                    row![
                        button(text("󰤱").size(11))
                            .style(theme::pin_btn(false))
                            .padding([3, 6])
                            .on_press(Message::ClipPinHistory(cid.clone(), preview.clone())),
                        text(glyph).size(11).color(theme::TEXT_MUTED),
                        button(text(short).size(11).color(theme::TEXT_WHITE))
                            .style(|_, _| button::Style {
                                background: None,
                                text_color: theme::TEXT_WHITE,
                                ..Default::default()
                            })
                            .width(Length::Fill)
                            .padding([2, 4])
                            .on_press(Message::ClipCopyHistory(cid.clone(), preview.clone())),
                        button(text("󰆏").size(10))
                            .style(theme::primary_btn)
                            .padding([4, 7])
                            .on_press(Message::ClipCopyHistory(cid.clone(), preview.clone())),
                        button(text("󰅖").size(10))
                            .style(theme::action_btn)
                            .padding([4, 7])
                            .on_press(Message::ClipDeleteHistory(cid.clone(), preview.clone())),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([6, 8])
                .width(Length::Fill)
                .style(theme::card_style),
            );
        }
    }

    if shown == 0 {
        let msg = if state.clip_loading {
            "Loading clips...".to_string()
        } else {
            format!("No clips found in {}", state.clip_folder)
        };
        list = list.push(
            container(text(msg).size(11).color(theme::TEXT_MUTED))
                .padding([20, 0])
                .center_x(Length::Fill),
        );
    }

    col.push(scrollable(list).height(Length::Fill)).into()
}

fn bar_color(pct: f32) -> Color {
    if pct >= 90.0 {
        theme::RED
    } else if pct >= 70.0 {
        theme::PEACH
    } else {
        theme::GREEN
    }
}

fn view_system(state: &ControlCenter) -> Element<'_, Message> {
    let s = &state.sys_snap;
    let cores_str = s
        .per_cpu
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, c)| format!("C{i}:{c:.0}%"))
        .collect::<Vec<_>>()
        .join("  ");

    let cpu_card = container(
        column![
            row![
                text(format!("󰘚  CPU: {:.1}%", s.cpu_pct))
                    .size(12)
                    .color(theme::TEXT_WHITE)
                    .width(Length::Fill),
                text(format!("{} • {} • Load {:.2}/{:.2}", s.freq_ghz, s.cpu_temp, s.load1, s.load5))
                    .size(10)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_DIM),
            ],
            progress_bar(0.0..=100.0, s.cpu_pct)
                .girth(6)
                .style(theme::progress_style(bar_color(s.cpu_pct))),
            text(cores_str).size(10).font(theme::FONT_MONO).color(theme::TEXT_DIM),
        ]
        .spacing(4),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    let swap_txt = if s.swap_total_gb > 0.01 {
        format!("Swap {:.1}/{:.1}G", s.swap_used_gb, s.swap_total_gb)
    } else {
        format!("Avail {:.1} GiB", s.ram_avail_gb)
    };
    let ram_card = container(
        column![
            row![
                text(format!("󰍛  RAM: {:.1} / {:.1} GiB ({:.0}%)", s.ram_used_gb, s.ram_total_gb, s.ram_pct))
                    .size(12)
                    .color(theme::TEXT_WHITE)
                    .width(Length::Fill),
                text(swap_txt).size(10).font(theme::FONT_MONO).color(theme::TEXT_DIM),
            ],
            progress_bar(0.0..=100.0, s.ram_pct)
                .girth(6)
                .style(theme::progress_style(bar_color(s.ram_pct))),
        ]
        .spacing(4),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    let disk_card = container(
        column![
            row![
                text(format!("󰋊  Disk: {:.0} / {:.0} GiB ({:.0}%)", s.disk_used_gb, s.disk_total_gb, s.disk_pct))
                    .size(12)
                    .color(theme::TEXT_WHITE)
                    .width(Length::Fill),
                text(format!("Up {}h {}m{}", s.uptime_h, s.uptime_m, s.nvme_temp))
                    .size(10)
                    .font(theme::FONT_MONO)
                    .color(theme::TEXT_DIM),
            ],
            progress_bar(0.0..=100.0, s.disk_pct)
                .girth(6)
                .style(theme::progress_style(bar_color(s.disk_pct))),
        ]
        .spacing(4),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    let mut proc_rows = column![text("󰓅  TOP PROCESSES (CPU)").size(10).color(theme::TEXT_MUTED)].spacing(4);
    for p in &s.top_procs {
        let short = if p.name.len() > 18 { &p.name[..18] } else { &p.name };
        proc_rows = proc_rows.push(row![
            text(format!("{short} ({})", p.pid))
                .size(10)
                .font(theme::FONT_MONO)
                .color(theme::TEXT_DIM)
                .width(Length::Fill),
            text(format!("CPU {:.1}%  •  MEM {:.1}%", p.cpu_pct, p.mem_pct))
                .size(10)
                .font(theme::FONT_MONO)
                .color(theme::TEXT_DIM),
        ]);
    }
    let proc_card = container(proc_rows)
        .padding([8, 10])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card_style);

    let btop_btn = button(container(text("󰨇  Open btop Monitor").size(11)).center_x(Length::Fill))
        .width(Length::Fill)
        .padding([6, 8])
        .style(theme::action_btn)
        .on_press(Message::PowerCmd("kitty --app-id=floating-term -- btop"));

    column![cpu_card, ram_card, disk_card, proc_card, btop_btn]
        .spacing(8)
        .into()
}

fn filter_event(
    event: Event,
    status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    match &event {
        Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            let is_ctrl_v = modifiers.command()
                && !modifiers.alt()
                && matches!(key.as_ref(), iced::keyboard::Key::Character("v" | "V"));
            let is_shift_ins = modifiers.shift()
                && matches!(
                    key.as_ref(),
                    iced::keyboard::Key::Named(iced::keyboard::key::Named::Insert)
                );
            if is_ctrl_v || is_shift_ins {
                return Some(Message::PasteShortcut);
            }
            if matches!(
                key.as_ref(),
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)
            ) {
                return Some(Message::Event(event));
            }
        }
        Event::Window(iced::window::Event::Focused | iced::window::Event::Unfocused) => {
            return Some(Message::Event(event));
        }
        _ => {}
    }
    if status == iced::event::Status::Ignored {
        Some(Message::Event(event))
    } else {
        None
    }
}

fn subscription(_state: &ControlCenter) -> Subscription<Message> {
    Subscription::batch([
        iced::time::every(Duration::from_secs(1)).map(|_| Message::SystemTick),
        ipc::spawn_ipc_listener(SOCK_NAME).map(Message::Ipc),
        iced::event::listen_with(filter_event),
    ])
}

pub fn run(args: &[String]) {
    // Disable smithay-clipboard's background Wayland thread (which races with layershellev
    // on the shared wl_display fd and can drop pointer/redraw wakeups). Ctrl+V / Shift+Insert
    // and the Paste button use async `wl-paste` instead.
    iced_layershell::disable_clipboard();

    let mut target = "network";
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--tab" && i + 1 < args.len() {
            target = args[i + 1].as_str();
            break;
        }
        i += 1;
    }

    ipc::close_other_popups(SOCK_NAME);
    if ipc::try_send_to_existing(SOCK_NAME, &format!("switch:{target}")) {
        return;
    }

    let _guard = SocketGuard::new(SOCK_NAME);
    let initial = Tab::from_str(target);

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
        move || ControlCenter::boot(initial),
        "waybar-control-center",
        update,
        view,
    )
    .layer_settings(layer_settings)
    .default_font(theme::FONT_UI)
    .theme(|_: &ControlCenter| theme::app_theme())
    .style(|_: &ControlCenter, t: &iced::Theme| theme::transparent_style(t))
    .scale_factor(|_: &ControlCenter| 1.15)
    .subscription(subscription)
    .run();
}
