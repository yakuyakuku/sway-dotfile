mod audio;
mod battery;
mod calendar;
mod clipboard_rofi;
mod cmd;
mod control_center;
mod display;
mod ipc;
mod netspeed;
mod notif_client;
mod notif_daemon;
mod sysinfo;
mod tailscale;
mod theme;
mod tray_overflow;
mod usb;

fn main() {
    // Keep wgpu (for proper Wayland ARGB transparency on full-screen backdrops),
    // but prefer the iGPU and skip NVIDIA's Vulkan ICD on hybrid Intel+NVIDIA laptops
    // so opening popups never wakes the sleeping dGPU.
    if std::env::var_os("WGPU_POWER_PREF").is_none() {
        std::env::set_var("WGPU_POWER_PREF", "low");
    }
    if std::env::var_os("VK_DRIVER_FILES").is_none()
        && std::env::var_os("VK_ICD_FILENAMES").is_none()
    {
        let intel = std::path::Path::new("/usr/share/vulkan/icd.d/intel_icd.json");
        let nvidia = std::path::Path::new("/usr/share/vulkan/icd.d/nvidia_icd.json");
        if intel.exists() && nvidia.exists() {
            std::env::set_var("VK_DRIVER_FILES", intel);
            std::env::set_var("VK_ICD_FILENAMES", intel);
        }
    }

    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "Usage: waybar-tools <subcommand> [args...]\n\
             Subcommands:\n  \
               netspeed\n  \
               tailscale [--popup|--status]\n  \
               notif-client [--watch|toggle|dnd|clear|status|close]\n  \
               notif-daemon\n  \
               clipboard-rofi\n  \
               calendar\n  \
               battery\n  \
               display\n  \
               audio\n  \
               usb [--watch|--eject-all|--status]\n  \
               tray-daemon\n  \
               tray-overflow [--watch|--status|--popup|--debug]\n  \
               control-center [--tab network|audio|bluetooth|clipboard|system]"
        );
        std::process::exit(1);
    }

    let sub = args[1].as_str();
    let rest = &args[2..];

    match sub {
        "netspeed" => netspeed::run(),
        "tailscale" => tailscale::run(rest),
        "notif-client" => notif_client::run(rest),
        "notif-daemon" => notif_daemon::run(),
        "clipboard-rofi" => clipboard_rofi::run(),
        "calendar" => calendar::run(),
        "battery" => battery::run(),
        "lid-trigger" => battery::run_lid_trigger(),
        "display" => display::run(),
        "audio" => audio::run(),
        "usb" => usb::run(rest),
        "tray-daemon" => tray_overflow::run_daemon(),
        "tray-overflow" => tray_overflow::run(rest),
        "control-center" => control_center::run(rest),
        "close-all" => ipc::close_other_popups(""),
        other => {
            eprintln!("Unknown subcommand: {other}");
            std::process::exit(1);
        }
    }
}
