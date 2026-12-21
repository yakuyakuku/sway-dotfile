use std::collections::HashMap;
use std::ffi::CString;
use std::fs;

#[derive(Debug, Clone, Default)]
pub struct ProcEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_pct: f32,
}

#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub cpu_pct: f32,
    pub per_cpu: Vec<f32>,
    pub freq_ghz: String,
    pub cpu_temp: String,
    pub nvme_temp: String,
    pub load1: f64,
    pub load5: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub ram_avail_gb: f64,
    pub ram_pct: f32,
    pub swap_used_gb: f64,
    pub swap_total_gb: f64,
    pub disk_used_gb: f64,
    pub disk_total_gb: f64,
    pub disk_pct: f32,
    pub uptime_h: u64,
    pub uptime_m: u64,
    pub top_procs: Vec<ProcEntry>,
}

#[derive(Default)]
pub struct SystemSampler {
    prev_total: Vec<(u64, u64)>, // (busy, total) per core
    prev_all_total: u64,
    prev_proc_ticks: HashMap<u32, u64>,
}

impl SystemSampler {
    pub fn new() -> Self {
        let mut s = Self::default();
        let _ = s.sample();
        s
    }

    pub fn sample(&mut self) -> SystemSnapshot {
        let mut snap = SystemSnapshot::default();

        // 1. CPU per-core from /proc/stat
        let mut cur_cores: Vec<(u64, u64)> = Vec::new();
        let mut cur_all_total: u64 = 0;
        if let Ok(stat) = fs::read_to_string("/proc/stat") {
            for line in stat.lines() {
                if line.starts_with("cpu ") {
                    let vals: Vec<u64> = line
                        .split_whitespace()
                        .skip(1)
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    cur_all_total = vals.iter().sum();
                } else if line.starts_with("cpu") {
                    let vals: Vec<u64> = line
                        .split_whitespace()
                        .skip(1)
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    if vals.len() >= 4 {
                        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
                        let total: u64 = vals.iter().sum();
                        cur_cores.push((total.saturating_sub(idle), total));
                    }
                }
            }
        }

        if self.prev_total.len() == cur_cores.len() && !cur_cores.is_empty() {
            for ((pb, pt), (cb, ct)) in self.prev_total.iter().zip(cur_cores.iter()) {
                let dt = ct.saturating_sub(*pt);
                let db = cb.saturating_sub(*pb);
                let pct = if dt > 0 {
                    (db as f32 / dt as f32) * 100.0
                } else {
                    0.0
                };
                snap.per_cpu.push(pct.clamp(0.0, 100.0));
            }
            snap.cpu_pct = snap.per_cpu.iter().sum::<f32>() / snap.per_cpu.len() as f32;
        } else {
            snap.per_cpu = vec![0.0; cur_cores.len()];
        }
        let delta_all_total = cur_all_total.saturating_sub(self.prev_all_total);
        self.prev_total = cur_cores;
        self.prev_all_total = cur_all_total;

        // 2. CPU frequency
        snap.freq_ghz = read_cpu_freq_ghz();

        // 3. Temperatures (hwmon)
        let (ct, nt) = read_hwmon_temps();
        snap.cpu_temp = ct;
        snap.nvme_temp = nt;

        // 4. Load average
        let mut loads = [0.0f64; 3];
        if unsafe { libc::getloadavg(loads.as_mut_ptr(), 3) } >= 2 {
            snap.load1 = loads[0];
            snap.load5 = loads[1];
        }

        // 5. Memory & Swap (/proc/meminfo)
        let mut mem_total_kb = 0u64;
        let mut mem_avail_kb = 0u64;
        let mut swap_total_kb = 0u64;
        let mut swap_free_kb = 0u64;
        if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
            for line in meminfo.lines() {
                if let Some((k, rest)) = line.split_once(':') {
                    let v = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);
                    match k {
                        "MemTotal" => mem_total_kb = v,
                        "MemAvailable" => mem_avail_kb = v,
                        "SwapTotal" => swap_total_kb = v,
                        "SwapFree" => swap_free_kb = v,
                        _ => {}
                    }
                }
            }
        }
        let mem_used_kb = mem_total_kb.saturating_sub(mem_avail_kb);
        let swap_used_kb = swap_total_kb.saturating_sub(swap_free_kb);
        let gib = 1024.0 * 1024.0;
        snap.ram_total_gb = mem_total_kb as f64 / gib;
        snap.ram_used_gb = mem_used_kb as f64 / gib;
        snap.ram_avail_gb = mem_avail_kb as f64 / gib;
        snap.ram_pct = if mem_total_kb > 0 {
            (mem_used_kb as f32 / mem_total_kb as f32) * 100.0
        } else {
            0.0
        };
        snap.swap_total_gb = swap_total_kb as f64 / gib;
        snap.swap_used_gb = swap_used_kb as f64 / gib;

        // 6. Disk usage (/)
        if let Ok(cpath) = CString::new("/") {
            let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
            if unsafe { libc::statvfs(cpath.as_ptr(), &mut st) } == 0 && st.f_blocks > 0 {
                let bsize = st.f_frsize as f64;
                let total = st.f_blocks as f64 * bsize;
                let free = st.f_bfree as f64 * bsize;
                let used = (total - free).max(0.0);
                let g = 1024.0 * 1024.0 * 1024.0;
                snap.disk_total_gb = total / g;
                snap.disk_used_gb = used / g;
                snap.disk_pct = ((used / total) * 100.0) as f32;
            }
        }

        // 7. Uptime
        if let Ok(up) = fs::read_to_string("/proc/uptime") {
            if let Some(secs) = up.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()) {
                let mins = (secs as u64) / 60;
                snap.uptime_h = mins / 60;
                snap.uptime_m = mins % 60;
            }
        }

        // 8. Top 4 processes by CPU%
        let num_cpus = snap.per_cpu.len().max(1) as f32;
        let page_kb = (unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64) / 1024;
        let mut new_ticks = HashMap::new();
        let mut procs = Vec::new();
        if let Ok(entries) = fs::read_dir("/proc") {
            for ent in entries.flatten() {
                let fname = ent.file_name();
                let Some(pid_str) = fname.to_str() else { continue };
                let Ok(pid) = pid_str.parse::<u32>() else { continue };
                let Ok(stat) = fs::read_to_string(ent.path().join("stat")) else { continue };
                let Some(lp) = stat.find('(') else { continue };
                let Some(rp) = stat.rfind(')') else { continue };
                let name = stat[lp + 1..rp].to_string();
                let fields: Vec<&str> = stat[rp + 2..].split_whitespace().collect();
                if fields.len() < 22 {
                    continue;
                }
                let utime: u64 = fields[11].parse().unwrap_or(0);
                let stime: u64 = fields[12].parse().unwrap_or(0);
                let rss_pages: u64 = fields[21].parse().unwrap_or(0);
                let total_ticks = utime + stime;
                new_ticks.insert(pid, total_ticks);

                let cpu_pct = if delta_all_total > 0 {
                    if let Some(&prev) = self.prev_proc_ticks.get(&pid) {
                        let d = total_ticks.saturating_sub(prev);
                        (d as f32 / delta_all_total as f32) * 100.0 * num_cpus
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let mem_pct = if mem_total_kb > 0 {
                    ((rss_pages * page_kb) as f32 / mem_total_kb as f32) * 100.0
                } else {
                    0.0
                };
                procs.push(ProcEntry {
                    pid,
                    name,
                    cpu_pct,
                    mem_pct,
                });
            }
        }
        self.prev_proc_ticks = new_ticks;
        procs.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.mem_pct
                        .partial_cmp(&a.mem_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        procs.truncate(4);
        snap.top_procs = procs;
        snap
    }
}

fn read_cpu_freq_ghz() -> String {
    if let Ok(khz) = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq") {
        if let Ok(v) = khz.trim().parse::<f64>() {
            return format!("{:.2} GHz", v / 1_000_000.0);
        }
    }
    if let Ok(info) = fs::read_to_string("/proc/cpuinfo") {
        for line in info.lines() {
            if line.starts_with("cpu MHz") {
                if let Some((_, v)) = line.split_once(':') {
                    if let Ok(mhz) = v.trim().parse::<f64>() {
                        return format!("{:.2} GHz", mhz / 1000.0);
                    }
                }
            }
        }
    }
    "-- GHz".to_string()
}

fn read_hwmon_temps() -> (String, String) {
    let mut cpu_temp = "--°C".to_string();
    let mut nvme_temp = String::new();
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return (cpu_temp, nvme_temp);
    };
    for ent in entries.flatten() {
        let p = ent.path();
        let name = fs::read_to_string(p.join("name"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let temp_mc = fs::read_to_string(p.join("temp1_input"))
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok());
        let Some(mc) = temp_mc else { continue };
        let deg = mc / 1000.0;
        if (name == "coretemp" || name == "k10temp" || name == "acpitz") && cpu_temp == "--°C" {
            cpu_temp = format!("{deg:.0}°C");
        } else if name == "nvme" && nvme_temp.is_empty() {
            nvme_temp = format!(" • NVMe {deg:.0}°C");
        }
    }
    (cpu_temp, nvme_temp)
}
