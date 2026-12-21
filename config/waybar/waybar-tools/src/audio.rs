use crate::cmd::run_capture;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct PortInfo {
    pub name: String,
    pub desc: String,
}

#[derive(Debug, Clone)]
pub struct SinkInfo {
    pub name: String,
    pub desc: String,
    pub short_label: String,
    pub active_port: String,
    pub port_desc: String,
    pub available_ports: Vec<PortInfo>,
    pub muted: bool,
    pub vol: u32,
}

#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub desc: String,
    pub muted: bool,
    pub vol: u32,
}

#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub index: u32,
    pub app_name: String,
    pub media_name: String,
    pub muted: bool,
    pub vol: u32,
}

#[derive(Debug, Clone, Default)]
pub struct AudioData {
    pub default_sink: String,
    pub sinks: Vec<SinkInfo>,
    pub active_sink: Option<SinkInfo>,
    pub active_source: Option<SourceInfo>,
    pub streams: Vec<StreamInfo>,
}

fn pactl_json(args: &[&str]) -> Vec<Value> {
    let mut full = vec!["--format=json"];
    full.extend_from_slice(args);
    let res = run_capture("pactl", &full);
    if res.success && !res.stdout.trim().is_empty() {
        serde_json::from_str(&res.stdout).unwrap_or_default()
    } else {
        Vec::new()
    }
}

fn extract_vol(val: Option<&Value>) -> u32 {
    let Some(obj) = val.and_then(Value::as_object) else {
        return 0;
    };
    let mut sum = 0u32;
    let mut cnt = 0u32;
    for ch in obj.values() {
        if let Some(vp) = ch.get("value_percent").and_then(Value::as_str) {
            if let Ok(v) = vp.trim_end_matches('%').parse::<u32>() {
                sum += v;
                cnt += 1;
            }
        }
    }
    if cnt == 0 {
        0
    } else {
        (sum / cnt).min(100)
    }
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn friendly_sink_label(desc: &str, port_desc: &str, port_product: &str) -> String {
    let lower_port = port_desc.to_ascii_lowercase();
    if lower_port.contains("hdmi") || lower_port.contains("displayport") {
        if !port_product.is_empty()
            && !port_product.eq_ignore_ascii_case("hdmi")
            && !port_product.eq_ignore_ascii_case("displayport")
        {
            return format!("HDMI ({})", port_product);
        }
        // e.g. "HDMI / DisplayPort 2" -> "HDMI 2", "HDMI / DisplayPort" -> "HDMI"
        if let Some(num) = port_desc
            .split_whitespace()
            .last()
            .filter(|w| w.chars().all(|c| c.is_ascii_digit()))
        {
            return format!("HDMI {num}");
        }
        return "HDMI".to_string();
    }
    if desc.starts_with("Built-in Audio") && !port_desc.is_empty() {
        return port_desc.to_string();
    }
    desc.to_string()
}

pub fn fetch_audio() -> AudioData {
    let info = run_capture("pactl", &["info"]);
    let mut def_sink = String::new();
    let mut def_source = String::new();
    for line in info.stdout.lines() {
        if let Some(v) = line.strip_prefix("Default Sink:") {
            def_sink = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Default Source:") {
            def_source = v.trim().to_string();
        }
    }

    let sinks: Vec<SinkInfo> = pactl_json(&["list", "sinks"])
        .into_iter()
        .filter_map(|s| {
            let name = s.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let desc = s
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Output Device")
                .to_string();
            let active_port = s
                .get("active_port")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut port_desc = String::new();
            let mut port_product = String::new();
            let mut available_ports = Vec::new();
            let mut has_ports = false;

            if let Some(ports) = s.get("ports").and_then(Value::as_array) {
                has_ports = !ports.is_empty();
                for p in ports {
                    let pname = p.get("name").and_then(Value::as_str).unwrap_or("");
                    let pdesc = p.get("description").and_then(Value::as_str).unwrap_or("");
                    let avail = p.get("availability").and_then(Value::as_str).unwrap_or("");
                    if pname == active_port {
                        port_desc = pdesc.to_string();
                        port_product = p
                            .get("properties")
                            .and_then(|pr| pr.get("device.product.name"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                    }
                    if avail != "not available" {
                        available_ports.push(PortInfo {
                            name: pname.to_string(),
                            desc: pdesc.to_string(),
                        });
                    }
                }
            }

            // Hide unplugged sinks (all ports "not available") unless currently default
            if has_ports && available_ports.is_empty() && name != def_sink {
                return None;
            }

            let short_label = friendly_sink_label(&desc, &port_desc, &port_product);
            Some(SinkInfo {
                name,
                desc,
                short_label,
                active_port,
                port_desc,
                available_ports,
                muted: s.get("mute").and_then(Value::as_bool).unwrap_or(false),
                vol: extract_vol(s.get("volume")),
            })
        })
        .collect();

    let active_sink = sinks
        .iter()
        .find(|s| s.name == def_sink)
        .or_else(|| sinks.first())
        .cloned();

    let sources: Vec<(String, SourceInfo)> = pactl_json(&["list", "sources"])
        .into_iter()
        .filter(|s| {
            !s.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .ends_with(".monitor")
        })
        .map(|s| {
            let name = s.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let info = SourceInfo {
                desc: s
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Microphone")
                    .to_string(),
                muted: s.get("mute").and_then(Value::as_bool).unwrap_or(false),
                vol: extract_vol(s.get("volume")),
            };
            (name, info)
        })
        .collect();

    let active_source = sources
        .iter()
        .find(|(n, _)| *n == def_source)
        .or_else(|| sources.first())
        .map(|(_, s)| s.clone());

    let streams: Vec<StreamInfo> = pactl_json(&["list", "sink-inputs"])
        .into_iter()
        .filter_map(|st| {
            let idx = st.get("index").and_then(Value::as_u64)? as u32;
            let props = st.get("properties");
            let app_name = props
                .and_then(|p| p.get("application.name").or_else(|| p.get("node.name")))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("Stream #{idx}"));
            let media_name = props
                .and_then(|p| p.get("media.name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(StreamInfo {
                index: idx,
                app_name,
                media_name,
                muted: st.get("mute").and_then(Value::as_bool).unwrap_or(false),
                vol: extract_vol(st.get("volume")),
            })
        })
        .collect();

    AudioData {
        default_sink: def_sink,
        sinks,
        active_sink,
        active_source,
        streams,
    }
}

pub fn run() {
    crate::control_center::run(&["--tab".to_string(), "audio".to_string()]);
}
