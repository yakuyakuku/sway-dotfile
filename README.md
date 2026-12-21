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

partial installs if you dont want the full sway setup:

```sh
./install.sh --bar-only        # waybar + waybar-tools popups only
./install.sh --yazi-only       # yazi + yazi-color only (no rust build needed)
./install.sh --bar-and-yazi    # waybar + yazi only, skips sway/kitty/rofi
./install.sh --no-build        # copy configs without building waybar-tools yet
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

> Note: Sway starts Waybar via `~/.config/waybar/scripts/start-waybar` so `waybar-tools tray-daemon` grabs `org.kde.StatusNotifierWatcher` before Waybar launches. If you use `--bar-only` or `--bar-and-yazi`, point your `swaybar_command` to `~/.config/waybar/scripts/start-waybar`.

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

## What was changed in Yazi

stock Yazi is already great, this just adds a bunch of custom lua layout and quality-of-life stuff so it feels closer to a full desktop file manager without leaving the terminal:

- **Pinned left sidebar + live USB drives** (`init.lua`, `pins.yazi`, `pins.conf`): clickable bookmarks panel on the left (`P` to pin/unpin the current folder, `Alt+Left` to navigate it with keyboard). also auto-scans removable USB drives and extra mounts via `lsblk` and `/proc/mounts` and mounts unmounted partitions on click using `udisksctl`.
- **Always-visible bottom metadata bar** (`MetaBar` in `init.lua`): sits right above the status bar and shows a DIR/FILE/LINK badge, file type, exact byte size or folder item count, selected count, permissions, owner, created/modified timestamps, and full path (plus symlink target if its a link).
- **Dual-scroll preview + rich metadata pane** (`rich-meta.yazi`): replaces the default file previewer for non-folders. images, video, audio cover art and PDFs show the visual preview on top with scrollable metadata underneath. text/code/JSON (`jq`), archives (`7z`), and binary files (hex dump) split into two independently scrollable halves (hover top or bottom half with mouse wheel, or press `Alt+Right` and `Tab` to switch halves on keyboard).
- **Spotlight command palette** (`spotlight.yazi`, press `/`): `fzf` popup listing all custom and built-in Yazi actions with a live docs/tips preview box below so you dont have to memorize keybinds.
- **Sort picker + live header badge** (`sort-menu.yazi`, press `,`): modal for switching sort mode, flipping asc/desc (`r`), and toggling dirs-first (`d`), paired with a live sort indicator in the top-right header.
- **Regex filter with cheatsheet** (`smart-filter.yazi`, press `f`): live regex filter input with a quick pattern guide right underneath it.
- **Global search across PC** (`global-search.yazi`): `Ctrl+p` fuzzy searches your whole machine using `plocate` with file/dir preview, `Ctrl+g` jumps to any folder under `~` using `fd`.
- **Trash restore** (`restore.yazi` + `trash-cli`): `u` restores the last trashed file, `U` opens an interactive trash picker, `g t` jumps straight into Trash.
- **Central color / theme system** (`palette.yazi`, `theme-picker.yazi`, `colors.conf`, `bin/yazi-color`): every custom widget, `fzf` command, ANSI escape and `theme.toml` pulls from one config file. press `T` in Yazi to live-preview 9 presets or type any custom `#hex` (it auto calculates tint, bright highlight and text contrast), or run `yazi-color` from a shell.
- **Small extras**: custom `size_and_mtime` linemode on every row, rounded `full-border`, live `git` status indicators, `zoxide` auto-tracking, `mount` (`M`), `ouch` compression (`C`), and custom icon coloring so folders/executables stand out in your accent color while regular files stay clean monochrome.
