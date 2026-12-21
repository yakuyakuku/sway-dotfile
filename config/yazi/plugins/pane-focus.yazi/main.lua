--- @since 26.5.6

local PIN_KEYS = {
	{ on = "j",          run = "down" },
	{ on = "<Down>",     run = "down" },
	{ on = "k",          run = "up" },
	{ on = "<Up>",       run = "up" },
	{ on = "<C-d>",      run = "page_down" },
	{ on = "<PageDown>", run = "page_down" },
	{ on = "<C-u>",      run = "page_up" },
	{ on = "<PageUp>",   run = "page_up" },
	{ on = "g",          run = "top" },
	{ on = "<Home>",     run = "top" },
	{ on = "G",          run = "bot" },
	{ on = "<End>",      run = "bot" },
	{ on = "<Enter>",    run = "enter" },
	{ on = "l",          run = "enter" },
	{ on = "<Right>",    run = "enter" },
	{ on = "<A-Right>",  run = "quit" },
	{ on = "<Esc>",      run = "quit" },
	{ on = "q",          run = "quit" },
}

local PREVIEW_KEYS = {
	{ on = "j",          run = "down" },
	{ on = "<Down>",     run = "down" },
	{ on = "k",          run = "up" },
	{ on = "<Up>",       run = "up" },
	{ on = "<C-d>",      run = "page_down" },
	{ on = "<PageDown>", run = "page_down" },
	{ on = "<C-u>",      run = "page_up" },
	{ on = "<PageUp>",   run = "page_up" },
	{ on = "g",          run = "top" },
	{ on = "<Home>",     run = "top" },
	{ on = "G",          run = "bot" },
	{ on = "<End>",      run = "bot" },
	{ on = "<Tab>",      run = "toggle_zone" },
	{ on = "<A-Up>",     run = "zone_top" },
	{ on = "<A-Down>",   run = "zone_meta" },
	{ on = "<A-Left>",   run = "quit" },
	{ on = "h",          run = "quit" },
	{ on = "<Left>",     run = "quit" },
	{ on = "<Esc>",      run = "quit" },
	{ on = "q",          run = "quit" },
}

local function get_state()
	_G.YAZI_PANE_FOCUS = _G.YAZI_PANE_FOCUS or {
		mode = "files",
		pin_idx = 1,
		pin_scroll = 0,
	}
	return _G.YAZI_PANE_FOCUS
end

local function get_selectable(entries)
	local sel = {}
	for i, e in ipairs(entries) do
		if not e.separator and (e.path or e.dev) then
			sel[#sel + 1] = i
		end
	end
	return sel
end

local enter_pins = ya.sync(function()
	local entries = _G.YAZI_BUILD_SIDEBAR_ENTRIES and _G.YAZI_BUILD_SIDEBAR_ENTRIES() or {}
	local sel = get_selectable(entries)
	if #sel == 0 then
		ya.notify { title = "Pinned Sidebar", content = "No pinned folders available", timeout = 2, level = "warn" }
		return false
	end

	local st = get_state()
	local cwd = tostring(cx.active.current.cwd):gsub("/+$", "")
	if cwd == "" then cwd = "/" end

	local matched = nil
	for _, idx in ipairs(sel) do
		local p = entries[idx].path
		if p == "" then p = "/" end
		if p == cwd then
			matched = idx
			break
		end
	end

	if matched then
		st.pin_idx = matched
	else
		local valid = false
		for _, idx in ipairs(sel) do
			if idx == st.pin_idx then
				valid = true
				break
			end
		end
		if not valid then
			st.pin_idx = sel[1]
		end
	end

	st.mode = "pins"
	ui.render()
	return true
end)

local move_pin = ya.sync(function(_, delta)
	local entries = _G.YAZI_BUILD_SIDEBAR_ENTRIES and _G.YAZI_BUILD_SIDEBAR_ENTRIES() or {}
	local sel = get_selectable(entries)
	if #sel == 0 then
		return
	end
	local st = get_state()
	local pos = 1
	for i, idx in ipairs(sel) do
		if idx == st.pin_idx then
			pos = i
			break
		end
	end
	pos = ya.clamp(1, pos + delta, #sel)
	st.pin_idx = sel[pos]
	ui.render()
end)

local jump_pin = ya.sync(function(_, where)
	local entries = _G.YAZI_BUILD_SIDEBAR_ENTRIES and _G.YAZI_BUILD_SIDEBAR_ENTRIES() or {}
	local sel = get_selectable(entries)
	if #sel == 0 then
		return
	end
	local st = get_state()
	st.pin_idx = (where == "top") and sel[1] or sel[#sel]
	ui.render()
end)

local open_selected_pin = ya.sync(function()
	local entries = _G.YAZI_BUILD_SIDEBAR_ENTRIES and _G.YAZI_BUILD_SIDEBAR_ENTRIES() or {}
	local st = get_state()
	local item = entries[st.pin_idx]
	st.mode = "files"
	ui.render()
	if _G.YAZI_OPEN_SIDEBAR_ITEM then
		_G.YAZI_OPEN_SIDEBAR_ITEM(item)
	elseif item and not item.separator and item.path then
		local target = item.path
		if target == "" then target = "/" end
		ya.emit("cd", { target })
	end
end)

local enter_preview = ya.sync(function()
	local st = get_state()
	st.mode = "preview"
	ui.render()
end)

local scroll_preview = ya.sync(function(_, units)
	local h = cx.active.current.hovered
	if not h then
		return
	end
	local rm = _G.RICH_META
	if not h.cha.is_dir and rm and rm.url == tostring(h.url) then
		if rm.last_zone == "top" and rm.top_max > 0 then
			rm.top_skip = ya.clamp(0, rm.top_skip + units, rm.top_max)
		elseif rm.meta_max > 0 then
			rm.meta_skip = ya.clamp(0, rm.meta_skip + units, rm.meta_max)
		elseif rm.top_max > 0 then
			rm.top_skip = ya.clamp(0, rm.top_skip + units, rm.top_max)
		end
		ya.emit("peek", { force = true, only_if = h.url })
	else
		ya.emit("seek", { units })
	end
	ui.render()
end)

local set_preview_zone = ya.sync(function(_, target)
	local rm = _G.RICH_META
	if not rm then
		return
	end
	if target == "top" and rm.top_max > 0 then
		rm.last_zone = "top"
	elseif target == "meta" and rm.meta_max > 0 then
		rm.last_zone = "meta"
	elseif target == "toggle" then
		if rm.last_zone == "top" and rm.meta_max > 0 then
			rm.last_zone = "meta"
		elseif rm.top_max > 0 then
			rm.last_zone = "top"
		end
	end
	ui.render()
end)

local exit_focus = ya.sync(function()
	local st = get_state()
	st.mode = "files"
	ui.render()
end)

local M = {}

function M:entry(job)
	local dir = job.args[1] or "left"

	if dir == "left" then
		if not enter_pins() then
			return
		end
		while true do
			local idx = ya.which { cands = PIN_KEYS, silent = true }
			local cand = idx and PIN_KEYS[idx]
			if not cand or cand.run == "quit" then
				exit_focus()
				return
			elseif cand.run == "down" then
				move_pin(1)
			elseif cand.run == "up" then
				move_pin(-1)
			elseif cand.run == "page_down" then
				move_pin(5)
			elseif cand.run == "page_up" then
				move_pin(-5)
			elseif cand.run == "top" then
				jump_pin("top")
			elseif cand.run == "bot" then
				jump_pin("bot")
			elseif cand.run == "enter" then
				open_selected_pin()
				return
			end
		end
	elseif dir == "right" then
		enter_preview()
		while true do
			local idx = ya.which { cands = PREVIEW_KEYS, silent = true }
			local cand = idx and PREVIEW_KEYS[idx]
			if not cand or cand.run == "quit" then
				exit_focus()
				return
			elseif cand.run == "down" then
				scroll_preview(2)
			elseif cand.run == "up" then
				scroll_preview(-2)
			elseif cand.run == "page_down" then
				scroll_preview(12)
			elseif cand.run == "page_up" then
				scroll_preview(-12)
			elseif cand.run == "top" then
				scroll_preview(-999999)
			elseif cand.run == "bot" then
				scroll_preview(999999)
			elseif cand.run == "toggle_zone" then
				set_preview_zone("toggle")
			elseif cand.run == "zone_top" then
				set_preview_zone("top")
			elseif cand.run == "zone_meta" then
				set_preview_zone("meta")
			end
		end
	end
end

return M
