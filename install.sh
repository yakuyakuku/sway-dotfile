#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BACKUP_DIR="$HOME/.config-backup-sway-dotfile-$(date +%Y%m%d-%H%M%S)"
BUILD_TOOLS=1
ONLY_BAR=0

usage() {
    cat <<'EOF'
Usage: ./install.sh [options]

Options:
  --bar-only    Only install Waybar config + build/install waybar-tools
  --no-build    Copy configs without running `cargo build --release`
  -h, --help    Show this help
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --bar-only) ONLY_BAR=1 ;;
        --no-build) BUILD_TOOLS=0 ;;
        -h|--help)  usage; exit 0 ;;
        *) echo "Unknown option: $1"; usage; exit 1 ;;
    esac
    shift
done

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
mkdir -p "$HOME/.config" "$HOME/.local/bin" "$HOME/Pictures"

install_dir "waybar"
chmod +x "$HOME/.config/waybar/scripts/start-waybar"

if [[ "$ONLY_BAR" -eq 0 ]]; then
    for dir in sway yazi kitty rofi swaylock gtk-3.0; do
        install_dir "$dir"
    done

    # Expand user-specific placeholders cleanly
    sed -i "s|__HOME__|$HOME|g" "$HOME/.config/swaylock/config"
    sed -i "s|__USER__|$USER|g" "$HOME/.config/yazi/keymap.toml"

    chmod +x \
        "$HOME/.config/sway/scripts/auto-workspace.py" \
        "$HOME/.config/sway/scripts/clip-normalize.sh" \
        "$HOME/.config/sway/scripts/screenshot.sh" \
        "$HOME/.config/sway/scripts/workspace-step.py" \
        "$HOME/.config/kitty/cheatsheet.sh"

    # Install wallpaper
    cp -n "$REPO_DIR/wallpaper/wallhaven_1qoegw.jpg" "$HOME/Pictures/wallhaven_1qoegw.jpg" || true
    echo "  -> Installed ~/Pictures/wallhaven_1qoegw.jpg"

    # Install yazi-color CLI helper
    install -m 755 "$REPO_DIR/bin/yazi-color" "$HOME/.local/bin/yazi-color"
    echo "  -> Installed ~/.local/bin/yazi-color"
fi

if [[ "$BUILD_TOOLS" -eq 1 ]]; then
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
echo "Reload Sway (Mod+Shift+c) or restart Waybar to apply."
echo "Tip: press 'T' inside Yazi (or run 'yazi-color --list') to change Yazi's accent color."
