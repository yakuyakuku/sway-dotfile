#!/usr/bin/env python3
import json
import subprocess
import sys

def main():
    direction = sys.argv[1] if len(sys.argv) > 1 else 'next'
    try:
        out = subprocess.check_output(['swaymsg', '-t', 'get_workspaces', '-r'])
        workspaces = json.loads(out)
    except Exception:
        workspaces = []

    focused = next((w for w in workspaces if w.get('focused')), None)
    cur = focused.get('num', 1) if focused else 1

    if direction == 'prev':
        target = 10 if cur <= 1 else cur - 1
    else:
        target = 1 if cur >= 10 else cur + 1

    subprocess.run(['swaymsg', 'workspace', 'number', str(target)])

if __name__ == '__main__':
    main()
