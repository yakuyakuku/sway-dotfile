#!/bin/bash
# Run by: wl-paste --watch clip-normalize.sh
# If the clipboard came from Flameshot/Qt (extra qt/kde image types), re-publish a clean image/png.
types=$(wl-paste -l 2>/dev/null)
if echo "$types" | grep -qE 'x-kde-force-image-copy|x-qt-image'; then
  tmp=$(mktemp --suffix=.png)
  wl-paste -t image/png > "$tmp" 2>/dev/null
  if [ -s "$tmp" ] && head -c4 "$tmp" | grep -q PNG; then
    wl-copy -t image/png < "$tmp"
  fi
  rm -f "$tmp"
fi
