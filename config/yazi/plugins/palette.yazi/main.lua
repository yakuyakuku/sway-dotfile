-- Central Yazi color palette loader, derivation engine, and theme.toml generator.
-- Reads ~/.config/yazi/colors.conf so init.lua, all plugins, and theme.toml stay 100% in sync.

local HOME = os.getenv("HOME") or ""
local CONF_PATH = HOME .. "/.config/yazi/colors.conf"
local THEME_PATH = HOME .. "/.config/yazi/theme.toml"

local M = {}

M.PRESETS = {
	{ key = "1", id = "endfield", name = "Endfield Yellow",   accent = "#f6e200", desc = "Original Arknights: Endfield surgical yellow" },
	{ key = "2", id = "cyan",     name = "Cyber Cyan",        accent = "#00e5ff", desc = "Electric neon cyan monochrome" },
	{ key = "3", id = "mauve",    name = "Catppuccin Mauve",  accent = "#cba6f7", desc = "Soft lavender-purple accent" },
	{ key = "4", id = "crimson",  name = "Crimson Alert",     accent = "#ff3b5c", desc = "High-contrast tactical red" },
	{ key = "5", id = "emerald",  name = "Emerald Matrix",    accent = "#39ff88", desc = "Crisp terminal phosphor green" },
	{ key = "6", id = "orange",   name = "Tactical Orange",   accent = "#ff8c24", desc = "Warm industrial amber-orange" },
	{ key = "7", id = "blue",     name = "Arctic Blue",       accent = "#5ea8ff", desc = "Clean cobalt ice blue" },
	{ key = "8", id = "pink",     name = "Sakura Pink",       accent = "#ff6eb4", desc = "Vibrant hot-pink accent" },
	{ key = "9", id = "mono",     name = "Pure Monochrome",   accent = "#eef0f4", desc = "Minimalist stark white-on-black" },
}

local DEFAULTS = {
	preset       = "endfield",
	accent       = "#f6e200",
	bg           = "#090a0c",
	bg_alt       = "#14161b",
	bg_parent    = "#181b21",
	bg_chip      = "#1b1e26",
	border       = "#252830",
	border_modal = "#2c303a",
	sep          = "#3d424f",
	text_bright  = "#ffffff",
	text         = "#eef0f4",
	text_mid     = "#c8cdd8",
	text_soft    = "#d4d8e0",
	text_dim     = "#8a92a4",
	text_muted   = "#666c7a",
	text_faint   = "#525866",
	link_icon    = "#b8bdc7",
	danger       = "#ff3b5c",
	danger_soft  = "#e05269",
	ok           = "#a6e3a1",
}

local function clamp(v, lo, hi)
	if v < lo then return lo end
	if v > hi then return hi end
	return v
end

function M.normalize_hex(s)
	if not s then return nil end
	local h = tostring(s):gsub("^%s+", ""):gsub("%s+$", ""):gsub("^#", "")
	if h:match("^%x%x%x$") then
		local r, g, b = h:sub(1, 1), h:sub(2, 2), h:sub(3, 3)
		return "#" .. (r .. r .. g .. g .. b .. b):lower()
	elseif h:match("^%x%x%x%x%x%x$") then
		return "#" .. h:lower()
	end
	return nil
end

function M.hex_to_rgb(hex)
	local h = M.normalize_hex(hex) or "#f6e200"
	local r = tonumber(h:sub(2, 3), 16) or 246
	local g = tonumber(h:sub(4, 5), 16) or 226
	local b = tonumber(h:sub(6, 7), 16) or 0
	return r, g, b
end

local function rgb_to_hex(r, g, b)
	return string.format(
		"#%02x%02x%02x",
		clamp(math.floor(r + 0.5), 0, 255),
		clamp(math.floor(g + 0.5), 0, 255),
		clamp(math.floor(b + 0.5), 0, 255)
	)
end

local function blend(hex_a, hex_b, t)
	local ar, ag, ab = M.hex_to_rgb(hex_a)
	local br, bg, bb = M.hex_to_rgb(hex_b)
	return rgb_to_hex(
		ar + (br - ar) * t,
		ag + (bg - ag) * t,
		ab + (bb - ab) * t
	)
end

local function luminance(hex)
	local r, g, b = M.hex_to_rgb(hex)
	return (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
end

local function derive(p)
	p.accent = M.normalize_hex(p.accent) or DEFAULTS.accent
	if not M.normalize_hex(p.accent_bright) then
		p.accent_bright = blend(p.accent, "#ffffff", 0.22)
	else
		p.accent_bright = M.normalize_hex(p.accent_bright)
	end
	if not M.normalize_hex(p.accent_tint) then
		p.accent_tint = blend(p.bg, p.accent, 0.11)
	else
		p.accent_tint = M.normalize_hex(p.accent_tint)
	end
	if not M.normalize_hex(p.on_accent) then
		p.on_accent = luminance(p.accent) >= 0.45 and p.bg or "#ffffff"
	else
		p.on_accent = M.normalize_hex(p.on_accent)
	end
	return p
end

local function read_conf()
	local p = {}
	for k, v in pairs(DEFAULTS) do
		p[k] = v
	end
	local fh = io.open(CONF_PATH, "r")
	if fh then
		for line in fh:lines() do
			local t = line:gsub("#.*$", "")
			-- Keep hex colors intact: only strip comments after whitespace or at start of line
			t = line:gsub("^%s*#.*$", "")
			local k, v = t:match("^%s*([%w_]+)%s*=%s*(.-)%s*$")
			if k and v and v ~= "" then
				-- Strip trailing inline comments preceded by whitespace
				v = v:gsub("%s+#.*$", ""):gsub("^['\"]", ""):gsub("['\"]$", "")
				if v ~= "" then
					p[k] = v
				end
			end
		end
		fh:close()
	end
	return derive(p)
end

function M.reload()
	local p = read_conf()
	_G.YAZI_PALETTE_CACHE = p
	return p
end

function M.get()
	if _G.YAZI_PALETTE_CACHE then
		return _G.YAZI_PALETTE_CACHE
	end
	return M.reload()
end

function M.find_preset(name)
	if not name then return nil end
	local low = tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", "")
	for _, pr in ipairs(M.PRESETS) do
		if pr.id == low or pr.name:lower() == low or pr.key == low then
			return pr
		end
	end
	return nil
end

function M.ansi_fg(hex, bold)
	local r, g, b = M.hex_to_rgb(hex)
	if bold then
		return string.format("\27[1;38;2;%d;%d;%dm", r, g, b)
	end
	return string.format("\27[38;2;%d;%d;%dm", r, g, b)
end

function M.ansi_fg_escaped(hex, bold)
	local r, g, b = M.hex_to_rgb(hex)
	if bold then
		return string.format("\\033[1;38;2;%d;%d;%dm", r, g, b)
	end
	return string.format("\\033[38;2;%d;%d;%dm", r, g, b)
end

function M.ansi_pill_escaped(fg_hex, bg_hex)
	local fr, fg, fb = M.hex_to_rgb(fg_hex)
	local br, bg, bb = M.hex_to_rgb(bg_hex)
	return string.format("\\033[1;38;2;%d;%d;%d;48;2;%d;%d;%dm", fr, fg, fb, br, bg, bb)
end

function M.fzf_colors(p)
	p = p or M.get()
	return string.format(
		"bg:%s,bg+:%s,fg:%s,fg+:%s,hl:%s,hl+:%s,border:%s,label:%s,prompt:%s,pointer:%s,info:%s,header:%s,preview-bg:%s,preview-border:%s,preview-label:%s",
		p.bg, p.accent_tint, p.text, p.accent, p.accent, p.accent_bright,
		p.accent, p.accent, p.accent, p.accent, p.text_dim, p.text_dim,
		p.bg, p.accent, p.accent
	)
end

function M.render_theme_toml(p)
	return string.format([[# Auto-generated from ~/.config/yazi/colors.conf (preset: %s, accent: %s)
# Change colors easily: press 'T' inside Yazi or run `yazi-color <preset|#hex>`

[mgr]
cwd = { fg = "%s", bold = true }

find_keyword  = { fg = "%s", bg = "%s", bold = true }
find_position = { fg = "%s", bg = "reset", bold = true }

symlink_target = { fg = "%s", italic = true }

marker_copied   = { fg = "%s", bg = "%s" }
marker_cut      = { fg = "%s", bg = "%s" }
marker_marked   = { fg = "%s", bg = "%s" }
marker_selected = { fg = "%s", bg = "%s" }
marker_symbol   = "│"

count_copied   = { fg = "%s", bg = "%s", bold = true }
count_cut      = { fg = "%s", bg = "%s", bold = true }
count_selected = { fg = "%s", bg = "%s", bold = true }

border_symbol = "│"
border_style  = { fg = "%s" }

[tabs]
active   = { fg = "%s", bg = "%s", bold = true }
inactive = { fg = "%s", bg = "%s" }

[mode]
normal_main = { fg = "%s", bg = "%s", bold = true }
normal_alt  = { fg = "%s", bg = "%s" }

select_main = { fg = "%s", bg = "%s", bold = true }
select_alt  = { fg = "%s", bg = "%s" }

unset_main  = { fg = "%s", bg = "%s", bold = true }
unset_alt   = { fg = "%s", bg = "%s" }

[indicator]
parent  = { fg = "%s", bg = "%s" }
current = { fg = "%s", bg = "%s", bold = true }
preview = { underline = true }

[status]
perm_sep   = { fg = "%s" }
perm_type  = { fg = "%s" }
perm_read  = { fg = "%s" }
perm_write = { fg = "%s" }
perm_exec  = { fg = "%s" }

progress_label  = { fg = "%s", bold = true }
progress_normal = { fg = "%s", bg = "%s" }
progress_error  = { fg = "%s", bg = "%s" }

[which]
border          = { fg = "%s" }
cand            = { fg = "%s", bold = true }
rest            = { fg = "%s" }
desc            = { fg = "%s" }
separator_style = { fg = "%s" }

[input]
border   = { fg = "%s" }
title    = { fg = "%s", bold = true }
value    = { fg = "%s" }
selected = { fg = "%s", bg = "%s" }

[confirm]
border  = { fg = "%s" }
title   = { fg = "%s", bold = true }
btn_yes = { fg = "%s", bg = "%s", bold = true }
btn_no  = { fg = "%s", bg = "%s" }

[pick]
border   = { fg = "%s" }
active   = { fg = "%s", bg = "%s", bold = true }
inactive = { fg = "%s" }

[spot]
border   = { fg = "%s" }
title    = { fg = "%s", bold = true }
tbl_col  = { fg = "%s" }
tbl_cell = { fg = "%s", bg = "%s", bold = true }

[tasks]
border  = { fg = "%s" }
title   = { fg = "%s", bold = true }
hovered = { fg = "%s", bg = "%s", bold = true }

[help]
on      = { fg = "%s", bold = true }
run     = { fg = "%s" }
desc    = { fg = "%s" }
hovered = { fg = "%s", bg = "%s", bold = true }
footer  = { fg = "%s", bg = "%s" }

[notify]
title_info  = { fg = "%s" }
title_warn  = { fg = "%s" }
title_error = { fg = "%s" }

[git]
modified  = { fg = "%s" }
added     = { fg = "%s" }
untracked = { fg = "%s" }
ignored   = { fg = "%s" }
deleted   = { fg = "%s", bold = true }
updated   = { fg = "%s", bold = true }
unstaged  = { fg = "%s" }
staged    = { fg = "%s", bold = true }

[filetype]
rules = [
	# Broken / orphan symlinks & dummy entries -> Alert Crimson
	{ url = "*",  is = "orphan", fg = "%s", bold = true },
	{ url = "*",  is = "dummy",  fg = "%s" },
	{ url = "*/", is = "dummy",  fg = "%s" },

	# Archives -> Subtle Crimson Accent
	{ mime = "**/application/{zip,rar,7z*,tar,gzip,xz,zstd,bzip*,lzma,compress,archive,cpio,arj,xar,ms-cab*}", fg = "%s" },

	# Hidden folders & dotfiles -> Muted Industrial Slate
	{ url = "**/.*/", fg = "%s" },
	{ url = "**/.*",  fg = "%s" },

	# Symlinks -> Cool Silver Italic
	{ url = "*", is = "link", fg = "%s", italic = true },

	# Executables -> Pure Crisp White
	{ url = "*", is = "exec", fg = "%s" },

	# Virtual FS
	{ mime = "vfs/{absent,stale}", fg = "%s" },

	# Folders -> Clean Bold White (accent stays on the folder icon only!)
	{ url = "*/", fg = "%s", bold = true },

	# Regular Files -> Refined Off-White Monochrome
	{ url = "*", fg = "%s" },
]

[icon]
prepend_dirs = [
	{ name = ".config",     text = "", fg = "%s" },
	{ name = ".git",        text = "", fg = "%s" },
	{ name = ".github",     text = "", fg = "%s" },
	{ name = ".npm",        text = "", fg = "%s" },
	{ name = "Desktop",     text = "", fg = "%s" },
	{ name = "Development", text = "", fg = "%s" },
	{ name = "Documents",   text = "", fg = "%s" },
	{ name = "Downloads",   text = "", fg = "%s" },
	{ name = "Library",     text = "", fg = "%s" },
	{ name = "Movies",      text = "", fg = "%s" },
	{ name = "Music",       text = "", fg = "%s" },
	{ name = "Pictures",    text = "", fg = "%s" },
	{ name = "Projects",    text = "", fg = "%s" },
	{ name = "Public",      text = "", fg = "%s" },
	{ name = "Videos",      text = "", fg = "%s" },
]
prepend_conds = [
	{ if = "orphan",        text = "", fg = "%s" },
	{ if = "link",          text = "", fg = "%s" },
	{ if = "dummy",         text = "", fg = "%s" },
	{ if = "dir & hovered", text = "", fg = "%s" },
	{ if = "dir",           text = "", fg = "%s" },
	{ if = "exec",          text = "", fg = "%s" },
	{ if = "!dir",          text = "", fg = "%s" },
]
]],
		p.preset, p.accent,
		p.text,
		p.on_accent, p.accent,
		p.accent,
		p.text_dim,
		p.text, p.text,
		p.danger, p.danger,
		p.text_muted, p.text_muted,
		p.accent, p.accent,
		p.bg, p.text,
		p.text_bright, p.danger,
		p.on_accent, p.accent,
		p.border,
		-- tabs
		p.on_accent, p.accent,
		p.text_dim, p.bg_alt,
		-- mode
		p.on_accent, p.accent,
		p.text, p.bg_alt,
		p.bg, p.text,
		p.accent, p.bg_alt,
		p.text_bright, p.danger,
		p.danger, p.bg_alt,
		-- indicator
		p.text, p.bg_parent,
		p.on_accent, p.accent,
		-- status
		p.sep,
		p.accent,
		p.text_mid,
		p.danger_soft,
		p.text,
		p.text,
		p.accent, p.bg_alt,
		p.danger, p.bg_alt,
		-- which
		p.border_modal,
		p.accent,
		p.text_muted,
		p.text_soft,
		p.sep,
		-- input
		p.accent,
		p.accent,
		p.text,
		p.on_accent, p.accent,
		-- confirm
		p.border_modal,
		p.accent,
		p.on_accent, p.accent,
		p.text, p.bg_alt,
		-- pick
		p.border_modal,
		p.on_accent, p.accent,
		p.text_soft,
		-- spot
		p.border_modal,
		p.accent,
		p.text,
		p.on_accent, p.accent,
		-- tasks
		p.border_modal,
		p.accent,
		p.on_accent, p.accent,
		-- help
		p.accent,
		p.text_mid,
		p.text,
		p.on_accent, p.accent,
		p.on_accent, p.accent,
		-- notify
		p.accent,
		p.accent,
		p.danger,
		-- git
		p.accent,
		p.text,
		p.text_muted,
		p.sep,
		p.danger,
		p.accent,
		p.accent,
		p.text,
		-- filetype
		p.danger, p.danger, p.danger,
		p.danger_soft,
		p.text_dim, p.text_muted,
		p.text_mid,
		p.text_bright,
		p.text_faint,
		p.text_bright,
		p.text_mid,
		-- icon prepend_dirs
		p.accent,
		p.text_dim, p.text_dim, p.text_dim,
		p.accent, p.accent, p.accent, p.accent, p.accent,
		p.accent, p.accent, p.accent, p.accent, p.accent, p.accent,
		-- icon prepend_conds
		p.danger,
		p.link_icon,
		p.danger,
		p.accent,
		p.accent,
		p.accent,
		p.text_dim
	)
end

local function write_conf(p)
	local content = string.format([[# Yazi Central Color Palette (single source of truth!)
# Change colors in 3 easy ways:
#   1. Inside Yazi: press 'T' (or '/' Spotlight -> Theme Picker)
#   2. Terminal:    yazi-color cyan | mauve | crimson | emerald | orange | blue | pink | mono | endfield | "#rrggbb"
#   3. Manual edit: tweak any hex below and run `yazi-color --apply`

preset        = %s
accent        = %s

# Optional overrides (uncomment to override auto-derived shades):
# accent_bright = %s
# accent_tint   = %s
# on_accent     = %s

# Base monochrome surfaces & text:
bg            = %s
bg_alt        = %s
bg_parent     = %s
bg_chip       = %s
border        = %s
border_modal  = %s
sep           = %s
text_bright   = %s
text          = %s
text_mid      = %s
text_soft     = %s
text_dim      = %s
text_muted    = %s
text_faint    = %s
link_icon     = %s
danger        = %s
danger_soft   = %s
ok            = %s
]],
		p.preset, p.accent,
		p.accent_bright, p.accent_tint, p.on_accent,
		p.bg, p.bg_alt, p.bg_parent, p.bg_chip,
		p.border, p.border_modal, p.sep,
		p.text_bright, p.text, p.text_mid, p.text_soft,
		p.text_dim, p.text_muted, p.text_faint, p.link_icon,
		p.danger, p.danger_soft, p.ok
	)
	local fh = io.open(CONF_PATH, "w")
	if not fh then return false, "Cannot write " .. CONF_PATH end
	fh:write(content)
	fh:close()
	return true
end

function M.write_theme_toml(p)
	p = p or M.reload()
	local fh = io.open(THEME_PATH, "w")
	if not fh then return false, "Cannot write " .. THEME_PATH end
	fh:write(M.render_theme_toml(p))
	fh:close()
	return true
end

function M.apply(spec)
	local p = read_conf()
	local label
	local preset = M.find_preset(spec)
	if preset then
		p.preset = preset.id
		p.accent = preset.accent
		p.accent_bright = nil
		p.accent_tint = nil
		p.on_accent = nil
		label = preset.name .. " (" .. preset.accent .. ")"
	else
		local hex = M.normalize_hex(spec)
		if not hex then
			return nil, "Invalid preset or hex color: " .. tostring(spec)
		end
		p.preset = "custom"
		p.accent = hex
		p.accent_bright = nil
		p.accent_tint = nil
		p.on_accent = nil
		label = "Custom (" .. hex .. ")"
	end

	p = derive(p)
	local ok1, err1 = write_conf(p)
	if not ok1 then return nil, err1 end
	local ok2, err2 = M.write_theme_toml(p)
	if not ok2 then return nil, err2 end

	_G.YAZI_PALETTE_CACHE = p
	return p, label
end

return M
