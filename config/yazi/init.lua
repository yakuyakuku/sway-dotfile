local P = require("palette")

-- 1. Auto-record every visited folder into zoxide (powers Shift+Z)
require("zoxide"):setup {
	update_db = true,
}

-- 2. Rounded full-border around all 3 panes (Superfile-style boxed UI)
require("full-border"):setup {
	set = "rounded",
}

-- 3. Live Git status signs next to files/folders in repos
require("git"):setup {
	order = 1500,
}

-- 4. Custom linemode: show BOTH file size + modified date cleanly on every row
function Linemode:size_and_mtime()
	local time = math.floor(self._file.cha.mtime or 0)
	local time_str = ""
	if time > 0 then
		if os.date("%Y", time) == os.date("%Y") then
			time_str = os.date("%b %d %H:%M", time)
		else
			time_str = os.date("%b %d  %Y", time)
		end
	end

	local size = self._file:size()
	local size_str = size and ya.readable_size(size) or "-"
	return string.format("%s  %s", size_str, time_str)
end

-- 5. Show user@host in the top-left header (refined Endfield monochrome + yellow separator)
Header:children_add(function()
	if ya.target_family() ~= "unix" then
		return ""
	end
	local c = P.get()
	return ui.Line {
		ui.Span(ya.user_name() .. "@" .. ya.host_name()):fg(c.text_dim),
		ui.Span(" // "):fg(c.accent):bold(),
	}
end, 500, Header.LEFT)

-- 5b. Show active pane focus indicator (or live sort badge) in the top-right header
local SORT_LABELS = {
	mtime        = "MODIFIED",
	btime        = "CREATED",
	natural      = "NATURAL",
	alphabetical = "A-Z",
	size         = "SIZE",
	extension    = "EXT",
	random       = "RANDOM",
	none         = "NONE",
}

Header:children_add(function()
	local c = P.get()
	local pf = _G.YAZI_PANE_FOCUS
	if pf and pf.mode == "pins" then
		return ui.Line {
			ui.Span(" PINNED "):fg(c.on_accent):bg(c.accent):bold(),
			ui.Span(" ↑/↓ move • Enter open • Alt+→ back "):fg(c.text_dim),
		}
	elseif pf and pf.mode == "preview" then
		local rm = _G.RICH_META
		local zone = ""
		if rm and rm.top_max and rm.top_max > 0 and rm.meta_max and rm.meta_max > 0 then
			zone = rm.last_zone == "top" and ": TOP" or ": META"
		end
		return ui.Line {
			ui.Span(" PREVIEW" .. zone .. " "):fg(c.on_accent):bg(c.accent):bold(),
			ui.Span(" ↑/↓ scroll • Tab split • Alt+← back "):fg(c.text_dim),
		}
	end

	local pref = cx.active.pref
	local by = pref.sort_by or "mtime"
	local rev = pref.sort_reverse == true
	local label = SORT_LABELS[by] or by:upper()
	local arrow = by == "random" and "⇄" or (rev and "↓" or "↑")
	return ui.Line {
		ui.Span(" SORT "):fg(c.text_dim),
		ui.Span(" " .. label .. " " .. arrow .. " "):fg(c.accent):bg(c.accent_tint):bold(),
		ui.Span(" , "):fg(c.text_faint),
	}
end, 500, Header.RIGHT)

-- 6. Always-visible Metadata Panel directly above the NOR status bar (files & folders)
local MetaBar = { _id = "metabar" }

function MetaBar:new(area, tab)
	return setmetatable({ _area = area, _tab = tab }, { __index = self })
end

function MetaBar:reflow()
	return { self }
end

function MetaBar:click() end
function MetaBar:scroll() end
function MetaBar:touch() end

local function fmt_time(ts)
	if not ts or ts <= 0 then
		return "-"
	end
	return os.date("%Y-%m-%d %H:%M:%S", math.floor(ts))
end

local function fmt_commas(n)
	local s = tostring(math.floor(n))
	return s:reverse():gsub("(%d%d%d)", "%1,"):reverse():gsub("^,", "")
end

local function kv(k, v, val_color)
	local c = P.get()
	return ui.Span(k .. ": "):fg(c.text_dim), ui.Span(v):fg(val_color or c.text)
end

function MetaBar:redraw()
	if self._area.h < 5 or self._area.w < 30 then
		return {}
	end

	local c = P.get()
	local h = self._tab.current.hovered
	local inner = self._area:pad(ui.Pad(1, 2, 1, 2))
	local lines

	if not h then
		lines = {
			ui.Line { ui.Span(" EMPTY "):fg(c.bg):bg(c.text_faint):bold(), ui.Span("  No file or folder hovered"):fg(c.text_dim) },
			ui.Line { kv("Directory", tostring(self._tab.current.cwd), c.text) },
		}
	else
		local cha = h.cha
		local is_dir = cha and cha.is_dir
		local is_link = cha and cha.is_link
		local kind_badge
		if is_link then
			kind_badge = ui.Span(" LINK "):fg(c.bg):bg(c.text_mid):bold()
		elseif is_dir then
			kind_badge = ui.Span(" DIR "):fg(c.on_accent):bg(c.accent):bold()
		else
			kind_badge = ui.Span(" FILE "):fg(c.bg):bg(c.text):bold()
		end

		local size_label, size_val
		if is_dir then
			size_label = "Items"
			local pf = self._tab.preview.folder
			if pf and pf.cwd == h.url then
				local n = #pf.files
				size_val = string.format("%d %s", n, n == 1 and "item" or "items")
			else
				local sz = h:size()
				size_val = sz and ya.readable_size(sz) or "-"
			end
		else
			size_label = "Size"
			local sz = h:size() or (cha and cha.len)
			if sz then
				size_val = string.format("%s (%s B)", ya.readable_size(sz), fmt_commas(sz))
			else
				size_val = "-"
			end
		end

		local ext = (not is_dir and h.url.ext and h.url.ext ~= "") and h.url.ext:upper() or (is_dir and "Folder" or "File")
		local perm = (cha and cha:perm()) or "-"
		local owner = "-"
		if ya.target_family() == "unix" and cha then
			local u = ya.user_name(cha.uid) or tostring(cha.uid)
			local g = ya.group_name(cha.gid) or tostring(cha.gid)
			owner = u .. ":" .. g
		end

		local created = fmt_time(cha and cha.btime)
		local modified = fmt_time(cha and cha.mtime)
		local sel_count = #self._tab.selected

		-- Row 1: Badge + Name + Type + Size/Items + Selected count
		local row1 = {
			kind_badge,
			ui.Span("  " .. h.name):fg(c.text_bright):bold(),
			ui.Span("   │   "):fg(c.border),
			ui.Span("Type: "):fg(c.text_muted), ui.Span(ext):fg(c.text_mid),
			ui.Span("   │   "):fg(c.border),
			ui.Span(size_label .. ": "):fg(c.text_muted), ui.Span(size_val):fg(c.text):bold(),
		}
		if sel_count > 0 then
			row1[#row1 + 1] = ui.Span("   │   "):fg(c.border)
			row1[#row1 + 1] = ui.Span(" Selected: " .. sel_count .. " "):fg(c.on_accent):bg(c.accent):bold()
		end

		-- Row 2: Perms + Owner + Created + Modified
		local row2 = {
			ui.Span("Perms: "):fg(c.text_muted), ui.Span(perm):fg(c.text_mid),
			ui.Span("   │   "):fg(c.border),
			ui.Span("Owner: "):fg(c.text_muted), ui.Span(owner):fg(c.text_mid),
			ui.Span("   │   "):fg(c.border),
			ui.Span("Created: "):fg(c.text_muted), ui.Span(created):fg(c.text_mid),
			ui.Span("   │   "):fg(c.border),
			ui.Span("Modified: "):fg(c.text_muted), ui.Span(modified):fg(c.text_mid),
		}

		-- Row 3: Full Path (+ symlink target if symlink)
		local row3 = {
			ui.Span("Path: "):fg(c.text_muted), ui.Span(tostring(h.url)):fg(c.text_dim),
		}
		if h.link_to then
			row3[#row3 + 1] = ui.Span("  ->  "):fg(c.accent):bold()
			row3[#row3 + 1] = ui.Span(tostring(h.link_to)):fg(c.text):italic()
		end

		lines = { ui.Line(row1), ui.Line(row2), ui.Line(row3) }
	end

	local title_rect = ui.Rect { x = self._area.x + 2, y = self._area.y, w = math.min(14, self._area.w - 4), h = 1 }

	return {
		ui.Clear(self._area),
		ui.Border(ui.Edge.ALL)
			:area(self._area)
			:type(ui.Border.ROUNDED)
			:style(ui.Style():fg(c.border)),
		ui.Text(ui.Line { ui.Span(" ▸ "):fg(c.accent):bold(), ui.Span("METADATA "):fg(c.text):bold() }):area(title_rect),
		ui.Text(lines):area(inner),
	}
end

-- 6b. Clickable Endfield Pinned Sidebar + Live USB/Removable Drives (reads ~/.config/yazi/pins.conf)
local function load_pins()
	if _G.YAZI_PINS_CACHE then
		return _G.YAZI_PINS_CACHE
	end
	local pins = {}
	local home = (os.getenv("HOME") or ""):gsub("/+$", "")
	local fh = io.open(home .. "/.config/yazi/pins.conf", "r")
	if fh then
		for line in fh:lines() do
			local t = line:gsub("^%s+", ""):gsub("%s+$", "")
			if t ~= "" and t:sub(1, 1) ~= "#" then
				local parts = {}
				for p in (t .. "|"):gmatch("([^|]*)|") do
					parts[#parts + 1] = p
				end
				if parts[3] and parts[4] and parts[4] ~= "" then
					local raw_path = parts[4]:gsub("^~", home):gsub("^%$HOME", home)
					pins[#pins + 1] = {
						key = parts[1] or "*",
						icon = parts[2] or "󰉋",
						label = parts[3],
						path = raw_path:gsub("/+$", ""),
					}
				end
			end
		end
		fh:close()
	end
	_G.YAZI_PINS_CACHE = pins
	return pins
end

local function parse_lsblk_line(line)
	local row = {}
	for k, v in line:gmatch('(%u+)="(.-)"') do
		row[k] = v
	end
	return row
end

local function is_system_mount(mp)
	return mp == "" or mp == "/" or mp == "/boot" or mp == "/boot/efi"
		or mp == "[SWAP]" or mp:match("^/var/") or mp == "/home"
end

local function is_extra_mount_path(mp, user)
	return mp:match("^/run/media/" .. user .. "/.+")
		or mp:match("^/var/run/media/" .. user .. "/.+")
		or mp:match("^/media/" .. user .. "/.+")
		or mp:match("^/media/[^/]+$")
		or mp:match("^/run/mount/.+")
		or mp:match("^/mnt/.+")
end

local function scan_usb_drives()
	local now = os.time()
	if _G.YAZI_USB_CACHE and _G.YAZI_USB_TS and (now - _G.YAZI_USB_TS) < 2 then
		return _G.YAZI_USB_CACHE
	end

	local drives = {}
	local seen_mp = {}
	local seen_dev = {}
	local usb_disks = {}
	local user = os.getenv("USER") or ""

	-- 1. Primary scan via lsblk: catches mounted & unmounted USB/removable drives + /mnt/* mounts
	local p = io.popen("lsblk -P -o NAME,LABEL,MOUNTPOINT,TRAN,RM,TYPE,FSTYPE 2>/dev/null")
	if p then
		for line in p:lines() do
			local r = parse_lsblk_line(line)
			local name = r.NAME or ""
			local label = r.LABEL or ""
			local mp = (r.MOUNTPOINT or ""):gsub("/+$", "")
			local tran = r.TRAN or ""
			local rm = r.RM or "0"
			local dtype = r.TYPE or ""
			local fstype = r.FSTYPE or ""

			local is_usb_bus = (tran == "usb" or tran == "mmc" or rm == "1")
			if dtype == "disk" and is_usb_bus and name ~= "" then
				usb_disks[name] = true
			end

			local on_usb_disk = false
			for dname in pairs(usb_disks) do
				if name == dname or name:sub(1, #dname) == dname then
					on_usb_disk = true
					break
				end
			end

			local removable = is_usb_bus or on_usb_disk
			local mountable_fs = fstype ~= "" and fstype ~= "swap" and fstype ~= "crypto_LUKS"
			local mounted = mp ~= "" and not is_system_mount(mp)

			if mounted and (removable or is_extra_mount_path(mp, user)) and not seen_mp[mp] then
				seen_mp[mp] = true
				seen_dev["/dev/" .. name] = true
				drives[#drives + 1] = {
					key = "*",
					icon = removable and "󰕓" or "󰋊",
					label = (label ~= "" and label) or mp:match("([^/]+)$") or name,
					path = mp,
					dev = "/dev/" .. name,
					is_usb = true,
					is_removable = removable,
					mounted = true,
				}
			elseif not mounted and mp == "" and removable and mountable_fs and (dtype == "part" or dtype == "disk") then
				local dev = "/dev/" .. name
				if not seen_dev[dev] then
					seen_dev[dev] = true
					drives[#drives + 1] = {
						key = "*",
						icon = "󰕓",
						label = (label ~= "" and label) or name,
						dev = dev,
						is_usb = true,
						is_removable = true,
						mounted = false,
					}
				end
			end
		end
		p:close()
	end

	-- 2. Fallback scan via /proc/mounts for FUSE / MTP / gvfs / manual mounts
	local uid = os.getenv("UID")
	local fh = io.open("/proc/mounts", "r")
	if fh then
		for line in fh:lines() do
			local _, mp = line:match("^(%S+)%s+(%S+)")
			if mp then
				mp = mp:gsub("\\040", " "):gsub("/+$", "")
				local is_gvfs = uid and mp:match("^/run/user/" .. uid .. "/gvfs/.+")
				if (is_extra_mount_path(mp, user) or is_gvfs) and not seen_mp[mp] then
					seen_mp[mp] = true
					local is_rem = (mp:match("^/run/media/") or mp:match("^/var/run/media/") or mp:match("^/media/") or is_gvfs) ~= nil
					drives[#drives + 1] = {
						key = "*",
						icon = is_rem and "󰕓" or "󰋊",
						label = mp:match("([^/]+)$") or mp,
						path = mp,
						is_usb = true,
						is_removable = is_rem,
						mounted = true,
					}
				end
			end
		end
		fh:close()
	end

	table.sort(drives, function(a, b)
		if (a.mounted ~= false) ~= (b.mounted ~= false) then
			return a.mounted ~= false
		end
		return a.label:lower() < b.label:lower()
	end)
	_G.YAZI_USB_CACHE = drives
	_G.YAZI_USB_TS = now
	return drives
end

local function open_sidebar_item(item)
	if not item or item.separator then
		return
	end
	if item.path then
		local target = item.path == "" and "/" or item.path
		ya.emit("cd", { target })
		return
	end
	if item.dev then
		local qdev = "'" .. item.dev:gsub("'", "'\\''") .. "'"
		local ok = os.execute("udisksctl mount --no-user-interaction -b " .. qdev .. " >/dev/null 2>&1")
		local mp
		if ok then
			local fh = io.popen("findmnt -n -o TARGET " .. qdev .. " 2>/dev/null")
			if fh then
				mp = (fh:read("*l") or ""):gsub("/+$", "")
				fh:close()
			end
		end
		_G.YAZI_USB_TS = nil
		if mp and mp ~= "" then
			ya.emit("cd", { mp })
			ya.notify { title = "USB / Storage", content = "Mounted " .. item.label .. " → " .. mp, timeout = 2.5 }
		else
			ya.notify { title = "USB / Storage", content = "Failed to mount " .. item.dev, timeout = 3, level = "error" }
		end
		ui.render()
	end
end

_G.YAZI_OPEN_SIDEBAR_ITEM = open_sidebar_item

local function build_sidebar_entries()
	local entries = {}
	local pins = load_pins()
	for _, p in ipairs(pins) do
		entries[#entries + 1] = p
	end
	local usbs = scan_usb_drives()
	if #usbs > 0 then
		entries[#entries + 1] = { separator = true, label = "STORAGE" }
		for _, u in ipairs(usbs) do
			entries[#entries + 1] = u
		end
	end
	return entries
end

_G.YAZI_BUILD_SIDEBAR_ENTRIES = build_sidebar_entries
_G.YAZI_PANE_FOCUS = _G.YAZI_PANE_FOCUS or {
	mode = "files",
	pin_idx = 1,
	pin_scroll = 0,
}

local PinSidebar = { _id = "pinsidebar" }

function PinSidebar:new(area, tab)
	return setmetatable({ _area = area, _tab = tab }, { __index = self })
end

function PinSidebar:reflow()
	return { self }
end

function PinSidebar:click(event, up)
	if up or not event.is_left then
		return
	end
	local pf = _G.YAZI_PANE_FOCUS
	local scroll = (pf and pf.pin_scroll) or 0
	local row = (event.y - self._area.y) + scroll
	local entries = build_sidebar_entries()
	local item = entries[row]
	open_sidebar_item(item)
end

function PinSidebar:scroll(event, step)
	local entries = build_sidebar_entries()
	local inner_h = math.max(1, self._area.h - 2)
	local max_scroll = math.max(0, #entries - inner_h)
	local pf = _G.YAZI_PANE_FOCUS
	pf.pin_scroll = ya.clamp(0, (pf.pin_scroll or 0) + step, max_scroll)
	ui.render()
end

function PinSidebar:touch() end

function PinSidebar:redraw()
	if self._area.w < 12 or self._area.h < 4 then
		return {}
	end
	local inner = self._area:pad(ui.Pad.xy(1, 1))
	local entries = build_sidebar_entries()
	local cwd = tostring(self._tab.current.cwd):gsub("/+$", "")
	local home = (os.getenv("HOME") or ""):gsub("/+$", "")
	local pf = _G.YAZI_PANE_FOCUS
	local focused = pf and pf.mode == "pins"
	local max_scroll = math.max(0, #entries - inner.h)
	local scroll = ya.clamp(0, (pf and pf.pin_scroll) or 0, max_scroll)

	if focused and pf.pin_idx then
		if pf.pin_idx < scroll + 1 then
			scroll = math.max(0, pf.pin_idx - 1)
		elseif pf.pin_idx > scroll + inner.h then
			scroll = math.min(max_scroll, pf.pin_idx - inner.h)
		end
	end
	if pf then
		pf.pin_scroll = scroll
	end

	local c = P.get()
	local lines = {}
	local max_label = math.max(4, inner.w - 6)

	for row = 1, inner.h do
		local i = scroll + row
		local p = entries[i]
		if not p then
			break
		end
		if p.separator then
			lines[#lines + 1] = ui.Line {
				ui.Span("─ " .. p.label):fg(c.text_faint):bold(),
			}
		else
			local active = p.path and ((cwd == p.path) or (p.path ~= "" and p.path ~= home and cwd:sub(1, #p.path + 1) == p.path .. "/"))
			local is_cursor = focused and (i == pf.pin_idx)
			local lbl = p.label
			local tag = ""
			if p.is_usb then
				if p.is_removable then
					tag = (p.mounted == false) and " USB○" or " USB"
				elseif p.mounted == false then
					tag = " ○"
				end
			end
			local avail = math.max(4, max_label - #tag)
			if #lbl > avail then
				lbl = lbl:sub(1, avail - 1) .. "…"
			end
			local key_hint = (p.key ~= "" and p.key ~= "*") and ("g" .. p.key) or ""
			if is_cursor then
				lines[#lines + 1] = ui.Line({
					ui.Span("▶ "):fg(c.accent):bold(),
					ui.Span(p.icon .. " "):fg(c.accent),
					ui.Span(lbl):fg(c.accent):bold(),
					ui.Span(tag):fg(c.text_mid):bold(),
					ui.Span(key_hint ~= "" and (" " .. key_hint) or ""):fg(c.text_dim),
				}):bg(c.accent_tint)
			elseif active then
				lines[#lines + 1] = ui.Line {
					ui.Span("▸ "):fg(c.accent):bold(),
					ui.Span(p.icon .. " "):fg(c.accent),
					ui.Span(lbl):fg(c.accent):bold(),
					ui.Span(tag):fg(c.text_dim),
				}
			elseif p.is_usb then
				local icon_fg = (p.mounted == false) and c.text_dim or (p.is_removable and c.ok or c.text_dim)
				local text_fg = (p.mounted == false) and c.text_dim or c.text
				local tag_fg = (p.mounted == false) and c.text_dim or c.accent
				lines[#lines + 1] = ui.Line {
					ui.Span("  "):fg(c.text_faint),
					ui.Span(p.icon .. " "):fg(icon_fg),
					ui.Span(lbl):fg(text_fg),
					ui.Span(tag):fg(tag_fg),
				}
			else
				lines[#lines + 1] = ui.Line {
					ui.Span("  "):fg(c.text_faint),
					ui.Span(p.icon .. " "):fg(c.text_dim),
					ui.Span(lbl):fg(c.text_mid),
					ui.Span(key_hint ~= "" and (" " .. key_hint) or ""):fg(c.text_faint),
				}
			end
		end
	end

	local title_rect = ui.Rect { x = self._area.x + 2, y = self._area.y, w = math.min(12, self._area.w - 4), h = 1 }
	local border_fg = focused and c.accent or c.border
	local title_line = focused
		and ui.Line { ui.Span(" ▶ PINNED "):fg(c.on_accent):bg(c.accent):bold() }
		or ui.Line { ui.Span(" ▸ "):fg(c.accent):bold(), ui.Span("PINNED "):fg(c.text):bold() }
	return {
		ui.Clear(self._area),
		ui.Border(ui.Edge.ALL)
			:area(self._area)
			:type(ui.Border.ROUNDED)
			:style(ui.Style():fg(border_fg)),
		ui.Text(title_line):area(title_rect),
		ui.Text(lines):area(inner),
	}
end

-- Insert PinSidebar (left) and MetaBar (bottom) around Tab (3 panes) and Status (NOR bar)
function Root:layout()
	local meta_h = self._area.h >= 14 and 5 or 0
	self._chunks = ui.Layout()
		:direction(ui.Layout.VERTICAL)
		:constraints({
			ui.Constraint.Length(1),
			ui.Constraint.Length(Tabs.height()),
			ui.Constraint.Fill(1),
			ui.Constraint.Length(meta_h),
			ui.Constraint.Length(1),
		})
		:split(self._area)

	local side_w = self._area.w >= 90 and 22 or 0
	self._body_chunks = ui.Layout()
		:direction(ui.Layout.HORIZONTAL)
		:constraints({
			ui.Constraint.Length(side_w),
			ui.Constraint.Fill(1),
		})
		:split(self._chunks[3])
end

function Root:build()
	self._children = {
		Backdrop:new(self._area),
		Header:new(self._chunks[1], cx.active),
		Tabs:new(self._chunks[2]),
		PinSidebar:new(self._body_chunks[1], cx.active),
		Tab:new(self._body_chunks[2], cx.active),
		MetaBar:new(self._chunks[4], cx.active),
		Status:new(self._chunks[5], cx.active),
		Modal:new(self._area),
	}
end

-- 7. Mouse-position-aware dual scrolling for the right Preview pane (top preview vs bottom metadata)
_G.RICH_META = _G.RICH_META or {
	url = nil,
	split_y = nil,
	top_skip = 0,
	meta_skip = 0,
	top_max = 0,
	meta_max = 0,
	last_zone = "meta",
}

local orig_preview_scroll = Preview.scroll
function Preview:scroll(event, step)
	local h = cx.active.current.hovered
	if not h or h.cha.is_dir then
		return orig_preview_scroll(self, event, step)
	end

	local st = _G.RICH_META
	local cur_url = tostring(h.url)
	if st.url ~= cur_url or not st.split_y then
		return orig_preview_scroll(self, event, step)
	end

	local delta = step
	if event and event.y and event.y < st.split_y and st.top_max > 0 then
		st.top_skip = ya.clamp(0, st.top_skip + delta, st.top_max)
		st.last_zone = "top"
	else
		st.meta_skip = ya.clamp(0, st.meta_skip + delta, st.meta_max)
		st.last_zone = "meta"
	end

	ya.emit("peek", { force = true, only_if = h.url })
end

-- 8. Refined Arknights: Endfield icon palette (tactical monochrome files + surgical yellow folders)
function Entity:icon()
	local icon = th.icon:match(self._file, { hovered = self._file.is_hovered })
	if not icon then
		return ""
	elseif self._file.is_hovered then
		return icon.text .. " "
	end

	local c = P.get()
	local f = self._file
	local cha = f.cha
	local is_hidden = f.name:sub(1, 1) == "."
	local color = c.text_dim
	if cha and cha.is_orphan then
		color = c.danger
	elseif cha and cha.is_dir then
		color = is_hidden and c.text_dim or c.accent
	elseif cha and cha.is_exec then
		color = c.accent
	elseif cha and cha.is_link then
		color = c.text_mid
	elseif is_hidden then
		color = c.text_faint
	end
	return ui.Line(icon.text .. " "):fg(color)
end
