--- @since 26.5.6
local P = require("palette")

local CARD_W = 58

local OPTIONS = {
	{ key = "m", id = "mtime",        label = "Modified Time", desc = "Latest edited / downloaded",  default_rev = true  },
	{ key = "n", id = "natural",      label = "Natural",       desc = "Human numbers (2 before 10)", default_rev = false },
	{ key = "a", id = "alphabetical", label = "Alphabetical",  desc = "Standard A-Z order",          default_rev = false },
	{ key = "s", id = "size",         label = "File Size",     desc = "Largest or smallest first",   default_rev = true  },
	{ key = "e", id = "extension",    label = "Extension",     desc = "Group by file type",          default_rev = false },
	{ key = "b", id = "btime",        label = "Created Time",  desc = "Filesystem birth timestamp",  default_rev = true  },
	{ key = "x", id = "random",       label = "Random",        desc = "Shuffle list order",          default_rev = false },
}

local KEYS = {
	{ on = "j",       run = "down" },
	{ on = "<Down>",  run = "down" },
	{ on = "k",       run = "up" },
	{ on = "<Up>",    run = "up" },
	{ on = "<Enter>", run = "apply" },
	{ on = "r",       run = "flip_dir" },
	{ on = "<Tab>",   run = "flip_dir" },
	{ on = "<Space>", run = "flip_dir" },
	{ on = "d",       run = "toggle_dirs" },
	{ on = "<Esc>",   run = "quit" },
	{ on = "q",       run = "quit" },
	{ on = ",",       run = "quit" },
}

for i, opt in ipairs(OPTIONS) do
	KEYS[#KEYS + 1] = { on = opt.key, run = "pick", idx = i }
end

local function dir_text(sort_by, reverse)
	if sort_by == "mtime" or sort_by == "btime" then
		return reverse and "↓ NEWEST" or "↑ OLDEST"
	elseif sort_by == "size" then
		return reverse and "↓ LARGEST" or "↑ SMALLEST"
	elseif sort_by == "random" then
		return "⇄ SHUFFLE"
	else
		return reverse and "↓ DESC" or "↑ ASC"
	end
end

local function pill(text, fg, bg)
	return ui.Span(" " .. text .. " "):fg(fg):bg(bg):bold()
end

local function pad_right(s, width)
	local len = #s
	if len >= width then
		return s:sub(1, width)
	end
	return s .. string.rep(" ", width - len)
end

local SortMenu = { _id = "sort_menu" }

function SortMenu:new(area)
	return setmetatable({ _area = area }, { __index = self })
end

function SortMenu:reflow()
	return { self }
end

function SortMenu:redraw()
	local c = P.get()
	local function keycap(text)
		return ui.Span(" " .. text .. " "):fg(c.on_accent):bg(c.accent):bold()
	end
	local function dim(text)
		return ui.Span(text):fg(c.text_dim)
	end

	local st = _G.YAZI_SORT_MENU or { cursor = 1 }
	local pref = cx.active.pref
	local cur_by = pref.sort_by or "mtime"
	local cur_rev = pref.sort_reverse == true
	local cur_dir = pref.sort_dir_first ~= false

	local card_h = #OPTIONS + 7
	local w = math.min(CARD_W, self._area.w - 2)
	local h = math.min(card_h, math.max(0, self._area.h - 2))
	if w < 36 or h < 9 then
		return {}
	end

	local x = self._area.x + math.floor((self._area.w - w) / 2)
	local y = self._area.y + math.floor((self._area.h - h) / 2)
	local rect = ui.Rect { x = x, y = y, w = w, h = h }
	local inner = rect:pad(ui.Pad(1, 2, 1, 2))
	local rule = string.rep("─", math.max(1, inner.w))

	local lines = {
		ui.Line {
			pill("SORT ORDER", c.on_accent, c.accent),
			dim("  "),
			pill(dir_text(cur_by, cur_rev), c.accent, c.accent_tint),
			dim(" "),
			pill(cur_dir and "DIRS: TOP" or "DIRS: MIXED", cur_dir and c.text or c.text_dim, c.bg_chip),
		},
		ui.Line { dim(rule) },
	}

	for i, opt in ipairs(OPTIONS) do
		local is_cursor = (i == st.cursor)
		local is_active = (opt.id == cur_by)
		local marker = is_active and "● " or "  "
		local name_col = pad_right(opt.label, 15)
		local desc_col = pad_right(opt.desc, math.max(0, inner.w - 26))

		if is_cursor then
			lines[#lines + 1] = ui.Line {
				ui.Span("▸ "):fg(c.on_accent):bg(c.accent):bold(),
				ui.Span("[" .. opt.key .. "] "):fg(c.on_accent):bg(c.accent):bold(),
				ui.Span(marker .. name_col):fg(c.on_accent):bg(c.accent):bold(),
				ui.Span(desc_col):fg(c.on_accent):bg(c.accent),
			}
		elseif is_active then
			lines[#lines + 1] = ui.Line {
				ui.Span("  "):bg(c.accent_tint),
				ui.Span("[" .. opt.key .. "] "):fg(c.accent):bg(c.accent_tint):bold(),
				ui.Span(marker .. name_col):fg(c.accent):bg(c.accent_tint):bold(),
				ui.Span(desc_col):fg(c.text_mid):bg(c.accent_tint),
			}
		else
			lines[#lines + 1] = ui.Line {
				ui.Span("  "),
				ui.Span("[" .. opt.key .. "] "):fg(c.accent):bold(),
				ui.Span(marker):fg(c.text_faint),
				ui.Span(name_col):fg(c.text),
				ui.Span(desc_col):fg(c.text_dim),
			}
		end
	end

	lines[#lines + 1] = ui.Line { dim(rule) }
	lines[#lines + 1] = ui.Line {
		keycap("r"), dim(" Flip ↑/↓  "),
		keycap("d"), dim(" Dirs Top  "),
		keycap("Enter"), dim(" Apply  "),
		keycap("Esc"), dim(" Close"),
	}

	return {
		ui.Clear(rect),
		ui.Text(""):area(rect):bg(c.bg),
		ui.Border(ui.Edge.ALL)
			:area(rect)
			:type(ui.Border.ROUNDED)
			:style(ui.Style():fg(c.accent):bg(c.bg)),
		ui.Text(lines):area(inner):bg(c.bg),
	}
end

local open_menu = ya.sync(function(state)
	local cur_by = cx.active.pref.sort_by or "mtime"
	local cursor = 1
	for i, opt in ipairs(OPTIONS) do
		if opt.id == cur_by then
			cursor = i
			break
		end
	end
	_G.YAZI_SORT_MENU = { cursor = cursor }

	if state.modal_id then
		Modal:children_remove(state.modal_id)
	end
	state.modal_id = Modal:children_add(SortMenu, 1000)
	ui.render()
end)

local close_menu = ya.sync(function(state)
	if state.modal_id then
		Modal:children_remove(state.modal_id)
		state.modal_id = nil
	end
	_G.YAZI_SORT_MENU = nil
	ui.render()
end)

local move_cursor = ya.sync(function(_, delta)
	local st = _G.YAZI_SORT_MENU
	if not st then return end
	st.cursor = ((st.cursor - 1 + delta) % #OPTIONS) + 1
	ui.render()
end)

local apply_sort = ya.sync(function(_, idx)
	local st = _G.YAZI_SORT_MENU
	local target_idx = idx or (st and st.cursor) or 1
	local opt = OPTIONS[target_idx]
	if not opt then return end

	local pref = cx.active.pref
	local cur_by = pref.sort_by or "mtime"
	local cur_rev = pref.sort_reverse == true
	local cur_dir = pref.sort_dir_first ~= false

	local next_rev = (cur_by == opt.id) and (not cur_rev) or opt.default_rev
	ya.emit("sort", { opt.id, reverse = next_rev, dir_first = cur_dir })
end)

local flip_direction = ya.sync(function()
	local pref = cx.active.pref
	local cur_by = pref.sort_by or "mtime"
	local cur_rev = pref.sort_reverse == true
	local cur_dir = pref.sort_dir_first ~= false
	ya.emit("sort", { cur_by, reverse = not cur_rev, dir_first = cur_dir })
	ui.render()
end)

local toggle_dirs_first = ya.sync(function()
	local pref = cx.active.pref
	local cur_by = pref.sort_by or "mtime"
	local cur_rev = pref.sort_reverse == true
	local cur_dir = pref.sort_dir_first ~= false
	ya.emit("sort", { cur_by, reverse = cur_rev, dir_first = not cur_dir })
	ui.render()
end)

local M = {}

function M:entry()
	open_menu()

	while true do
		local idx = ya.which { cands = KEYS, silent = true }
		local cand = idx and KEYS[idx]
		if not cand or cand.run == "quit" then
			close_menu()
			return
		elseif cand.run == "down" then
			move_cursor(1)
		elseif cand.run == "up" then
			move_cursor(-1)
		elseif cand.run == "flip_dir" then
			flip_direction()
		elseif cand.run == "toggle_dirs" then
			toggle_dirs_first()
		elseif cand.run == "apply" then
			apply_sort(nil)
			close_menu()
			return
		elseif cand.run == "pick" then
			apply_sort(cand.idx)
			close_menu()
			return
		end
	end
end

return M
