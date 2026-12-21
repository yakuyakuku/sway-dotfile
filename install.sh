#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKUP_DIR="$HOME/.config-backup-sway-dotfile-$(date +%Y%m%d-%H%M%S)"
BUILD_TOOLS=1
INSTALL_ALL=1
INSTALL_BAR=0
INSTALL_YAZI=0

usage() {
    cat <<'EOF'
Usage: ./install.sh [options]

Options:
  --bar-only       Only install Waybar config + build/install waybar-tools
  --yazi-only      Only install Yazi config + yazi-color CLI (skips Rust build)
  --bar-and-yazi   Only install Waybar (+ waybar-tools) and Yazi (+ yazi-color)
  --no-build       Copy configs without running `cargo build --release`
  -h, --help       Show this help
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --bar-only)
            INSTALL_ALL=0
            INSTALL_BAR=1
            ;;
        --yazi-only)
            INSTALL_ALL=0
            INSTALL_YAZI=1
            ;;
        --bar-and-yazi)
            INSTALL_ALL=0
            INSTALL_BAR=1
            INSTALL_YAZI=1
            ;;
        --no-build)
            BUILD_TOOLS=0
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown option: $1"
            usage
            exit 1
            ;;
    esac
    shift
done

if [[ "$INSTALL_ALL" -eq 1 ]]; then
    INSTALL_BAR=1
    INSTALL_YAZI=1
fi

backup_if_exists() {
    local target="$1"
    if [[ -e "$target" || -L "$target" ]]; then
        mkdir -p "$BACKUP_DIR"
        local rel="${target#"$HOME"/}"
        mkdir -p "$BACKUP_DIR/$(dirname "$rel")"
        cp -a "$target" "$BACKUP_DIR/$rel"
    fi
}

install_dir() {
    local name="$1"
    local src="$REPO_DIR/config/$name"
    local dst="$HOME/.config/$name"
    backup_if_exists "$dst"
    mkdir -p "$dst"
    rsync -a --exclude target --exclude '__pycache__' "$src/" "$dst/"
    echo "  -> Installed ~/.config/$name"
}

echo "==> Installing configs (existing files backed up to $BACKUP_DIR if present)"
mkdir -p "$HOME/.config" "$HOME/.local/bin"

if [[ "$INSTALL_BAR" -eq 1 ]]; then
    install_dir "waybar"
    chmod +x "$HOME/.config/waybar/scripts/start-waybar"
fi

if [[ "$INSTALL_YAZI" -eq 1 ]]; then
    install_dir "yazi"
    sed -i "s|__USER__|$USER|g" "$HOME/.config/yazi/keymap.toml"
    install -m 755 "$REPO_DIR/bin/yazi-color" "$HOME/.local/bin/yazi-color"
    echo "  -> Installed ~/.local/bin/yazi-color"
fi

if [[ "$INSTALL_ALL" -eq 1 ]]; then
    mkdir -p "$HOME/Pictures"
    for dir in sway kitty rofi swaylock gtk-3.0; do
        install_dir "$dir"
    done

    sed -i "s|__HOME__|$HOME|g" "$HOME/.config/swaylock/config"

    chmod +x \
        "$HOME/.config/sway/scripts/auto-workspace.py" \
        "$HOME/.config/sway/scripts/clip-normalize.sh" \
        "$HOME/.config/sway/scripts/screenshot.sh" \
        "$HOME/.config/sway/scripts/workspace-step.py" \
        "$HOME/.config/kitty/cheatsheet.sh"

    cp -n "$REPO_DIR/wallpaper/wallhaven_1qoegw.jpg" "$HOME/Pictures/wallhaven_1qoegw.jpg" || true
    echo "  -> Installed ~/Pictures/wallhaven_1qoegw.jpg"
fi

if [[ "$INSTALL_BAR" -eq 1 && "$BUILD_TOOLS" -eq 1 ]]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo ""
        echo "!! 'cargo' not found in PATH. Install Rust (rustup / pacman -S rust) and run:"
        echo "   cd ~/.config/waybar/waybar-tools && cargo build --release"
        echo "   install -m 755 target/release/waybar-tools ~/.config/waybar/scripts/waybar-tools"
        exit 1
    fi
    echo "==> Building waybar-tools (release)..."
    (
        cd "$HOME/.config/waybar/waybar-tools"
        cargo build --release
    )
    install -m 755 \
        "$HOME/.config/waybar/waybar-tools/target/release/waybar-tools" \
        "$HOME/.config/waybar/scripts/waybar-tools.new"
    mv -f \
        "$HOME/.config/waybar/scripts/waybar-tools.new" \
        "$HOME/.config/waybar/scripts/waybar-tools"
    echo "  -> Built & installed ~/.config/waybar/scripts/waybar-tools"
fi

echo ""
echo "Done!"
if [[ -d "$BACKUP_DIR" ]]; then
    echo "Backups saved to: $BACKUP_DIR"
fi
if [[ "$INSTALL_BAR" -eq 1 ]]; then
    echo "Reload Sway (Mod+Shift+c) or restart Waybar to apply bar changes."
fi
if [[ "$INSTALL_YAZI" -eq 1 ]]; then
    echo "Tip: press 'T' inside Yazi (or run 'yazi-color --list') to change Yazi's accent color."
fi
