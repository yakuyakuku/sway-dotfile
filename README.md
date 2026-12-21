**Disclaimer:** this is AI-assisted code slop thrown together for my own Sway setup. I am not maintaining this as a polished distro/project — use, fork, or rip out whatever parts you want.

# sway-dotfile

My personal Sway + Waybar + Yazi setup on Arch Linux, loosely styled after the black/monochrome + yellow (`#f6e200`) look of Arknights: Endfield. I made this purely for fun because I like that UI style — I am **not** affiliated or associated with Hypergryph, Gryphline, or Arknights: Endfield in any way.

## Screenshots

![Desktop & Waybar](screenshots/1.png)

![Waybar Control Center Dropdown](screenshots/2.png)

![Yazi File Manager & Kitty](screenshots/3.png)

## What's in here

- **Waybar + custom Rust popups (`waybar-tools`)** — pure black top strip with `iced` + `iced_layershell` dropdowns instead of external GTK applets:
  - **Control Center** (`Wi-Fi`, `Sound`, `BT`, `Clips`, `System` monitor + power row)
  - **Standalone popups** for Calendar, Battery/power profiles + lid action, Display/brightness + night light (`wlsunset`), removable USB mount/eject, Notification center + toasts (`org.freedesktop.Notifications` daemon), and Tailscale (auto-hides completely if `tailscale` isn't installed)
  - **Dynamic tray overflow** (`tray-daemon`) — acts as `org.kde.StatusNotifierWatcher` and measures your monitor width/scale (not hardcoded to 1080p); when tray icons get close to touching the center clock, the oldest ones fold into a `󰅀` dropdown and pop right back onto the bar once you close apps
- **Yazi** — pinned sidebar + live USB/storage mounts, bottom metadata bar, dual-scroll preview + metadata (`rich-meta`), Spotlight command palette (`/`), sort picker (`,`), regex filter (`f`), global search (`Ctrl+p` / `Ctrl+g`), trash restore (`u` / `U`), and an easy theme/color switcher (`T` inside Yazi or `yazi-color` in terminal)
- **Sway** — minimal config + drop-ins in `config.d/` (Flameshot bindings that let you screenshot open Waybar dropdowns, `cliphist` clipboard history, auto-workspace script that moves games/fullscreen apps onto an empty workspace)
- **Screen sharing & recording** — for Discord/Vesktop, OBS, and browser window sharing on Sway, I use my patched [xdg-desktop-portal-luminous](https://github.com/yakuyakuku/xdg-desktop-portal-luminous) fork instead of `xdg-desktop-portal-wlr` (gives proper per-window capture + dark picker UI)
- **Kitty, Rofi, Swaylock, GTK3** — matching dark monochrome + yellow configs

## Quick Install

```sh
git clone https://github.com/yakuyakuku/sway-dotfile.git
cd sway-dotfile
chmod +x install.sh
./install.sh
```

Existing configs in `~/.config/` are backed up automatically to `~/.config-backup-sway-dotfile-<timestamp>` before anything is overwritten.

If you only want the Waybar + `waybar-tools` popups without touching your Sway/Yazi/Kitty configs:

```sh
./install.sh --bar-only
```

Or copy configs without compiling `waybar-tools` yet:

```sh
./install.sh --no-build
```

### Dependencies

Core packages (Arch):
```sh
sudo pacman -S sway waybar rust cargo kitty rofi yazi swaylock \
  flameshot grim wl-clipboard cliphist libnotify \
  networkmanager bluez-utils pipewire-pulse brightnessctl upower udisks2 udiskie \
  fzf fd jq 7zip trash-cli lua librsvg \
  noto-fonts ttf-jetbrains-mono ttf-nerd-fonts-symbols
```

Optional:
- [xdg-desktop-portal-luminous](https://github.com/yakuyakuku/xdg-desktop-portal-luminous) — for per-window screen sharing / recording in Discord (Vesktop), OBS, browsers, etc. on Sway
- `tailscale` — Waybar module hides itself automatically if not installed
- `wlsunset` — night light toggle in the Display popup
- `btop`, `pavucontrol`, `nm-connection-editor`, `plocate` — extra tools opened from buttons/shortcuts
- `tuned` — power profile buttons in the Battery popup
- `lxqt-policykit` / `polkit-gnome` — polkit auth agent

> Note: Sway starts Waybar through `~/.config/waybar/scripts/start-waybar` so `waybar-tools tray-daemon` grabs `org.kde.StatusNotifierWatcher` before Waybar launches. If you use `--bar-only`, point your own `swaybar_command` (or autostart) to `~/.config/waybar/scripts/start-waybar`.

## Changing Yazi Colors

If yellow isn't your thing, all Yazi colors (including `init.lua`, `theme.toml`, and all custom plugins) read from `~/.config/yazi/colors.conf`:

- **Inside Yazi:** press `T` for the live-preview Theme Picker (9 presets, or hit `c` for any custom `#rrggbb` hex).
- **From terminal:**
  ```sh
  yazi-color --list
  yazi-color cyan        # or mauve, crimson, emerald, orange, blue, pink, mono, endfield
  yazi-color "#00ffaa"   # any hex
  ```

## Handy Keybinds

### Sway
| Key | Action |
| --- | --- |
| `Super+Return` / `Alt+Space` | Kitty terminal |
| `Super+Space` | Rofi launcher |
| `Super+v` | Clipboard manager (Waybar Control Center) |
| `Print` / `Super+Shift+s` | Flameshot area screenshot (captures open Waybar dropdowns too) |
| `Shift+Print` | Fullscreen screenshot to clipboard |
| `Super+q` / `Super+Shift+q` | Close window |
| `Super+Tab` / `Super+\`` | Cycle / step workspaces |
| `Super+Shift+c` | Reload Sway |

### Yazi
| Key | Action |
| --- | --- |
| `/` | Spotlight command palette |
| `T` | Theme / color picker |
| `,` | Sort picker |
| `f` | Regex filter with cheatsheet |
| `Ctrl+p` / `Ctrl+g` | Global file search (`plocate`) / folder jump (`fd`) |
| `u` / `U` | Restore last trashed file / interactive trash picker |
| `P` | Pin or unpin current folder in sidebar |
| `Alt+Left` / `Alt+Right` | Focus pinned sidebar / preview pane |

## Credits

- **Wallpaper** (`wallpaper/wallhaven_1qoegw.jpg` — Touhou Project / Eientei): art by **xiaobanjie (节鸽 / banjie)** — [Pixiv](https://www.pixiv.net/en/users/6179964) · [Wallhaven (`1qoegw`)](https://wallhaven.cc/w/1qoegw). All rights belong to the original artist.
- **Yazi plugins bundled/referenced:** [yazi-rs/plugins](https://github.com/yazi-rs/plugins) (`full-border`, `git`, `mount`), [boydaihungst/mediainfo](https://github.com/boydaihungst/mediainfo.yazi), [boydaihungst/restore](https://github.com/boydaihungst/restore.yazi), [ndtoan96/ouch](https://github.com/ndtoan96/ouch.yazi).
- **Visual inspiration:** Arknights: Endfield UI palette (fan-made config only, not affiliated with Hypergryph / Gryphline in any way).
