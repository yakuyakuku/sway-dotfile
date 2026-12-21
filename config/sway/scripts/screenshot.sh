#!/bin/bash
# Flameshot -> clean image/png clipboard (fixes blank pastes in Firefox/LibreWolf)
# usage: screenshot.sh gui|full|screen
mode=${1:-gui}
tmp=$(mktemp --suffix=.png)
case "$mode" in
  gui)    flameshot gui --raw > "$tmp" ;;
  full)   flameshot full --raw > "$tmp" ;;
  screen) flameshot screen --raw > "$tmp" ;;
esac
if [ -s "$tmp" ] && head -c4 "$tmp" | grep -q PNG; then
  wl-copy -t image/png < "$tmp"
  cp "$tmp" ~/Pictures/screenshot_$(date +%Y%m%d_%H%M%S).png
  notify-send -t 1500 "Screenshot" "Copied to clipboard and saved to ~/Pictures"
fi
rm -f "$tmp"
