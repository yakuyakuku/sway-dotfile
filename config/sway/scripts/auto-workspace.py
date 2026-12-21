#!/usr/bin/env python3
"""
Sway IPC daemon: automatically moves games and fullscreen applications
to the next empty workspace when they share a workspace with other windows.

Zero external dependencies (pure Python stdlib talking directly to $SWAYSOCK).
"""

import fcntl
import json
import os
import re
import socket
import struct
import sys
import time

MAGIC = b"i3-ipc"
HEADER_STRUCT = struct.Struct("=6sII")

IPC_RUN_COMMAND = 0
IPC_GET_WORKSPACES = 1
IPC_SUBSCRIBE = 2
IPC_GET_TREE = 4
IPC_EVENT_WINDOW = 0x80000003

# Game identifiers (matched case-insensitively against app_id / XWayland class / instance)
GAME_PATTERNS = [
    re.compile(r"^steam_app_\d+$", re.I),
    re.compile(r"^gamescope$", re.I),
    re.compile(r"\.exe$", re.I),
    re.compile(r"^wine", re.I),
    re.compile(r"^proton", re.I),
    re.compile(r"^lutris$", re.I),
    re.compile(r"^heroic$", re.I),
    re.compile(r"^ryujinx", re.I),
    re.compile(r"^yuzu|^suyu|^citron|^dolphin-emu|^pcsx2|^rpcs3|^retroarch", re.I),
    re.compile(r"^minecraft", re.I),
    re.compile(r"^osu!?", re.I),
    re.compile(r"^moonlight$", re.I),
    re.compile(r"^cs2$|^dota2$|^hl2_linux$|^tf_linux64$", re.I),
    re.compile(r"^factorio$|^terraria$|^stardew|^celeste$|^hollow_knight", re.I),
]

# Apps skipped for fullscreen_mode auto-move (e.g. web browsers so fullscreening a
# YouTube video doesn't rip the browser away, and screenshot overlays like Flameshot).
IGNORE_FULLSCREEN_APPS = {
    "librewolf",
    "firefox",
    "firefox-esr",
    "chromium",
    "google-chrome",
    "brave-browser",
    "zen",
    "zen-beta",
    "microsoft-edge",
    "vivaldi-stable",
    "flameshot",
    "org.flameshot.flameshot",
}


def acquire_single_instance_lock():
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR", "/tmp")
    lock_path = os.path.join(runtime_dir, "sway-auto-workspace.lock")
    lock_fd = open(lock_path, "w")
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(0)
    lock_fd.write(f"{os.getpid()}\n")
    lock_fd.flush()
    return lock_fd


def ipc_send(sock, msg_type, payload=""):
    data = payload.encode("utf-8") if isinstance(payload, str) else payload
    sock.sendall(HEADER_STRUCT.pack(MAGIC, len(data), msg_type) + data)


def ipc_recv(sock):
    header = b""
    while len(header) < HEADER_STRUCT.size:
        chunk = sock.recv(HEADER_STRUCT.size - len(header))
        if not chunk:
            raise EOFError("Sway IPC socket closed")
        header += chunk
    magic, length, msg_type = HEADER_STRUCT.unpack(header)
    if magic != MAGIC:
        raise ValueError("Invalid i3-ipc magic")
    body = b""
    while len(body) < length:
        chunk = sock.recv(length - len(body))
        if not chunk:
            raise EOFError("Sway IPC socket closed mid-message")
        body += chunk
    return msg_type, json.loads(body.decode("utf-8"))


def ipc_query(sock_path, msg_type, payload=""):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.connect(sock_path)
        ipc_send(s, msg_type, payload)
        _, resp = ipc_recv(s)
        return resp


def get_window_ids(container):
    ids = []
    app_id = container.get("app_id")
    if app_id:
        ids.append(str(app_id))
    wprops = container.get("window_properties") or {}
    for key in ("class", "instance"):
        val = wprops.get(key)
        if val:
            ids.append(str(val))
    return ids


def is_cheat_engine(container):
    title = (container.get("name") or "").lower()
    if "cheat engine" in title:
        return True
    wprops = container.get("window_properties") or {}
    wtype = (wprops.get("window_type") or "").lower()
    if wtype in ("dialog", "utility", "popup_menu", "dropdown_menu"):
        return True
    return False


def is_game(container):
    if is_cheat_engine(container):
        return False
    for ident in get_window_ids(container):
        for pat in GAME_PATTERNS:
            if pat.search(ident):
                return True
    return False


def is_ignored_browser(container):
    for ident in get_window_ids(container):
        if ident.lower() in IGNORE_FULLSCREEN_APPS:
            return True
    return False


def count_workspace_windows(node, same_ids=None):
    """Count leaf client windows inside a workspace node (ignoring companion windows of the same app)."""
    if node.get("pid") and node.get("type") in ("con", "floating_con"):
        if same_ids:
            node_ids = {i.lower() for i in get_window_ids(node)}
            if node_ids & same_ids:
                return 0
        return 1
    total = 0
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        total += count_workspace_windows(child, same_ids)
    return total


def find_window_workspace(node, target_id, current_ws=None):
    """Return (workspace_node, other_window_count_on_workspace) for target con_id."""
    if node.get("type") == "workspace":
        current_ws = node
    if node.get("id") == target_id:
        if current_ws is None:
            return None, 0
        same_ids = {i.lower() for i in get_window_ids(node)}
        return current_ws, count_workspace_windows(current_ws, same_ids)
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        ws, count = find_window_workspace(child, target_id, current_ws)
        if ws is not None:
            return ws, count
    return None, 0


def next_empty_workspace_num(workspaces):
    used = {w.get("num") for w in workspaces if isinstance(w.get("num"), int) and w.get("num") > 0}
    for n in range(1, 30):
        if n not in used:
            return n
    return max(used, default=1) + 1


def maybe_move_to_new_workspace(sock_path, container, moved_ids):
    con_id = container.get("id")
    if not con_id or con_id in moved_ids:
        return

    tree = ipc_query(sock_path, IPC_GET_TREE)
    ws, win_count = find_window_workspace(tree, con_id)
    if ws is None:
        return
    # Already alone (or only sharing with same-app windows like Cheat Engine) — no need to move it
    if win_count == 0:
        moved_ids.add(con_id)
        return

    workspaces = ipc_query(sock_path, IPC_GET_WORKSPACES)
    target_num = next_empty_workspace_num(workspaces)
    moved_ids.add(con_id)

    cmd = (
        f"[con_id={con_id}] move container to workspace number {target_num}; "
        f"workspace number {target_num}; "
        f"[con_id={con_id}] focus"
    )
    ipc_query(sock_path, IPC_RUN_COMMAND, cmd)


def main():
    sock_path = os.environ.get("SWAYSOCK")
    if not sock_path:
        sys.exit(1)

    _lock = acquire_single_instance_lock()
    moved_ids = set()

    while True:
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sub:
                sub.connect(sock_path)
                ipc_send(sub, IPC_SUBSCRIBE, json.dumps(["window"]))
                _, ack = ipc_recv(sub)
                if not ack.get("success"):
                    time.sleep(1)
                    continue

                while True:
                    msg_type, event = ipc_recv(sub)
                    if msg_type != IPC_EVENT_WINDOW:
                        continue
                    change = event.get("change")
                    container = event.get("container") or {}
                    con_id = container.get("id")

                    if change == "close":
                        moved_ids.discard(con_id)
                        continue

                    if change == "new":
                        if is_game(container) or (
                            container.get("fullscreen_mode") == 1
                            and not is_ignored_browser(container)
                        ):
                            maybe_move_to_new_workspace(sock_path, container, moved_ids)
                    elif change == "fullscreen_mode":
                        if container.get("fullscreen_mode") == 1 and (
                            is_game(container) or not is_ignored_browser(container)
                        ):
                            maybe_move_to_new_workspace(sock_path, container, moved_ids)
        except (EOFError, ConnectionError, OSError):
            if not os.path.exists(sock_path):
                break
            time.sleep(1)


if __name__ == "__main__":
    main()
