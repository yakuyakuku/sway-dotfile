**Disclaimer:** this is AI-assisted code slop i threw together for my own sway setup. not gonna maintain this like a real project, feel free to use or fork whatever you want from it.

# sway-dotfile

my personal Sway + Waybar + Yazi dots on Arch, loosely inspired by the black/monochrome + yellow (`#f6e200`) look from Arknights: Endfield. made this just for fun because i like the style, not affiliated or associated with Hypergryph, Gryphline, or Arknights: Endfield in any way.

## Screenshots

![Desktop & Waybar](screenshots/1.png)

![Waybar Control Center Dropdown](screenshots/2.png)

![Yazi File Manager & Kitty](screenshots/3.png)

## What's in here

- **Waybar + `waybar-tools` (Rust)** - plain black top bar with custom `iced` + `iced_layershell` popups instead of external gtk applets:
  - Control Center with Wi-Fi, Sound, Bluetooth, Clipboard history, System monitor and power buttons
  - Separate popups for Calendar, Battery (power profiles + lid action), Display (brightness + `wlsunset`), removable USB mount/eject, Notification center + toasts, and Tailscale (auto hides itself if you dont have tailscale installed)
  - Auto tray overflow (`tray-daemon`) that watches your monitor width/scale and folds the oldest tray icons into a `󰅀` dropdown when the right side gets too close to the clock, then puts them back once you close apps
- **Yazi** - pinned sidebar with live USB/storage mounts, bottom metadata bar, dual scroll preview + metadata (`rich-meta`), Spotlight palette (`/`), sort picker (`,`), regex filter (`f`), global search (`Ctrl+p` / `Ctrl+g`), trash restore (`u` / `U`), and an easy color switcher (`T` inside yazi or `yazi-color` in terminal)
- **Sway** - base config + drop-ins in `config.d/` (flameshot binds that can actually screenshot open waybar dropdowns, `cliphist` clipboard daemon, and an auto-workspace script that moves games/fullscreen apps to an empty workspace)
- **Screen sharing / recording** - for Discord (Vesktop), OBS, or browser screen sharing on Sway i use my patched [xdg-desktop-portal-luminous](https://github.com/yakuyakuku/xdg-desktop-portal-luminous) fork instead of `xdg-desktop-portal-wlr` so per-window capture actually works properly
- **Kitty, Rofi, Swaylock, GTK3** - matching dark monochrome + yellow configs

## Install

```sh
git clone https://github.com/yakuyakuku/sway-dotfile.git
cd sway-dotfile
chmod +x install.sh
./install.sh
```

it backs up your existing `~/.config/` stuff to `~/.config-backup-sway-dotfile-<timestamp>` before overwriting anything.

if you only want the waybar + popups without touching sway/yazi/kitty:

```sh
./install.sh --bar-only
```

or copy configs without building `waybar-tools` yet:

```sh
./install.sh --no-build
```

### Dependencies

Arch packages:
```sh
sudo pacman -S sway waybar rust cargo kitty rofi yazi swaylock \
  flameshot grim wl-clipboard cliphist libnotify \
  networkmanager bluez-utils pipewire-pulse brightnessctl upower udisks2 udiskie \
  fzf fd jq 7zip trash-cli lua librsvg \
  noto-fonts ttf-jetbrains-mono ttf-nerd-fonts-symbols
```

Optional stuff:
- [xdg-desktop-portal-luminous](https://github.com/yakuyakuku/xdg-desktop-portal-luminous) for Discord/Vesktop, OBS and browser per-window screen sharing/recording on Sway
- `tailscale` (waybar hides the icon automatically if its not installed)
- `wlsunset` for night light toggle in the Display popup
- `btop`, `pavucontrol`, `nm-connection-editor`, `plocate` for extra shortcuts/buttons
- `tuned` for power profile buttons in the Battery popup
- `lxqt-policykit` or `polkit-gnome` for polkit prompts

> Note: Sway starts Waybar via `~/.config/waybar/scripts/start-waybar` so `waybar-tools tray-daemon` grabs `org.kde.StatusNotifierWatcher` before Waybar launches. If you use `--bar-only`, point your `swaybar_command` to `~/.config/waybar/scripts/start-waybar`.

## Changing Yazi colors

if you dont like yellow, all yazi colors (`init.lua`, `theme.toml`, and all custom plugins) read from `~/.config/yazi/colors.conf`:

- **Inside Yazi:** press `T` for the live-preview Theme Picker (9 presets, or press `c` for any custom `#rrggbb` hex)
- **From terminal:**
  ```sh
  yazi-color --list
  yazi-color cyan        # or mauve, crimson, emerald, orange, blue, pink, mono, endfield
  yazi-color "#00ffaa"   # any hex
  ```

## Keybinds

### Sway
| Key | Action |
| --- | --- |
| `Super+Return` / `Alt+Space` | Kitty terminal |
| `Super+Space` | Rofi launcher |
| `Super+v` | Clipboard manager (Waybar Control Center) |
| `Print` / `Super+Shift+s` | Flameshot area screenshot (works with open Waybar dropdowns too) |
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

- **Wallpaper** (`wallpaper/wallhaven_1qoegw.jpg`, Touhou Project / Eientei): art by **xiaobanjie (节鸽 / banjie)** on [Pixiv](https://www.pixiv.net/en/users/6179964) / [Wallhaven (`1qoegw`)](https://wallhaven.cc/w/1qoegw). all credit goes to the original artist.
- **Yazi plugins:** [yazi-rs/plugins](https://github.com/yazi-rs/plugins) (`full-border`, `git`, `mount`), [boydaihungst/mediainfo](https://github.com/boydaihungst/mediainfo.yazi), [boydaihungst/restore](https://github.com/boydaihungst/restore.yazi), [ndtoan96/ouch](https://github.com/ndtoan96/ouch.yazi).
- **Style:** inspired by Arknights: Endfield UI colors, purely fan made and not affiliated with Hypergryph or Gryphline.
