--- @since 26.5.6
local P = require("palette")

local CARD_W = 60

local KEYS = {
	{ on = "j",       run = "down" },
	{ on = "<Down>",  run = "down" },
	{ on = "k",       run = "up" },
	{ on = "<Up>",    run = "up" },
	{ on = "<Enter>", run = "apply" },
	{ on = "c",       run = "custom" },
	{ on = "<Esc>",   run = "quit" },
	{ on = "q",       run = "quit" },
	{ on = "T",       run = "quit" },
}

for i, pr in ipairs(P.PRESETS) do
	KEYS[#KEYS + 1] = { on = pr.key, run = "pick", idx = i }
end

local function pad_right(s, width)
	local len = #s
	if len >= width then
		return s:sub(1, width)
	end
	return s .. string.rep(" ", width - len)
end

local ThemeMenu = { _id = "theme_picker" }

function ThemeMenu:new(area)
	return setmetatable({ _area = area }, { __index = self })
end

function ThemeMenu:reflow()
	return { self }
end

function ThemeMenu:redraw()
	local st = _G.YAZI_THEME_MENU or { cursor = 1 }
	local cur = P.get()

	local card_h = #P.PRESETS + 8
	local w = math.min(CARD_W, self._area.w - 2)
	local h = math.min(card_h, math.max(0, self._area.h - 2))
	if w < 38 or h < 10 then
		return {}
	end

	local x = self._area.x + math.floor((self._area.w - w) / 2)
	local y = self._area.y + math.floor((self._area.h - h) / 2)
	local rect = ui.Rect { x = x, y = y, w = w, h = h }
	local inner = rect:pad(ui.Pad(1, 2, 1, 2))
	local rule = string.rep("─", math.max(1, inner.w))

	local function keycap(txt)
		return ui.Span(" " .. txt .. " "):fg(cur.on_accent):bg(cur.accent):bold()
	end
	local function dim(txt)
		return ui.Span(txt):fg(cur.text_dim)
	end

	local lines = {
		ui.Line {
			ui.Span(" THEME PICKER "):fg(cur.on_accent):bg(cur.accent):bold(),
			dim("  "),
			ui.Span(" " .. cur.preset:upper() .. " " .. cur.accent .. " "):fg(cur.accent):bg(cur.accent_tint):bold(),
		},
		ui.Line { dim(rule) },
	}

	for i, pr in ipairs(P.PRESETS) do
		local is_cursor = (i == st.cursor)
		local is_saved = (pr.id == st.saved_preset)
		local marker = is_saved and "● " or "  "
		local name_col = pad_right(pr.name, 18)
		local hex_col = pad_right(pr.accent, 9)
		local desc_w = math.max(0, inner.w - 39)
		local desc_col = pad_right(pr.desc, desc_w)

		if is_cursor then
			lines[#lines + 1] = ui.Line {
				ui.Span("▸ "):fg(cur.on_accent):bg(cur.accent):bold(),
				ui.Span("[" .. pr.key .. "] "):fg(cur.on_accent):bg(cur.accent):bold(),
				ui.Span("██"):fg(pr.accent):bg(cur.bg),
				ui.Span(" "):bg(cur.accent),
				ui.Span(marker .. name_col):fg(cur.on_accent):bg(cur.accent):bold(),
				ui.Span(hex_col):fg(cur.on_accent):bg(cur.accent),
				ui.Span(desc_col):fg(cur.on_accent):bg(cur.accent),
			}
		elseif is_saved then
			lines[#lines + 1] = ui.Line {
				ui.Span("  "):bg(cur.accent_tint),
				ui.Span("[" .. pr.key .. "] "):fg(cur.accent):bg(cur.accent_tint):bold(),
				ui.Span("██ "):fg(pr.accent):bg(cur.accent_tint),
				ui.Span(marker .. name_col):fg(cur.accent):bg(cur.accent_tint):bold(),
				ui.Span(hex_col):fg(cur.text_mid):bg(cur.accent_tint),
				ui.Span(desc_col):fg(cur.text_dim):bg(cur.accent_tint),
			}
		else
			lines[#lines + 1] = ui.Line {
				ui.Span("  "),
				ui.Span("[" .. pr.key .. "] "):fg(cur.accent):bold(),
				ui.Span("██ "):fg(pr.accent),
				ui.Span(marker):fg(cur.text_faint),
				ui.Span(name_col):fg(cur.text),
				ui.Span(hex_col):fg(cur.text_muted),
				ui.Span(desc_col):fg(cur.text_dim),
			}
		end
	end

	lines[#lines + 1] = ui.Line { dim(rule) }
	lines[#lines + 1] = ui.Line {
		ui.Span("  "),
		ui.Span("[c] "):fg(cur.accent):bold(),
		ui.Span("Custom #HEX color... "):fg(cur.text),
		dim("(or run: yazi-color <preset|#hex>)"),
	}
	lines[#lines + 1] = ui.Line {
		keycap("↑/↓"), dim(" Live preview  "),
		keycap("Enter"), dim(" Save  "),
		keycap("c"), dim(" Custom hex  "),
		keycap("Esc"), dim(" Cancel"),
	}

	return {
		ui.Clear(rect),
		ui.Text(""):area(rect):bg(cur.bg),
		ui.Border(ui.Edge.ALL)
			:area(rect)
			:type(ui.Border.ROUNDED)
			:style(ui.Style():fg(cur.accent):bg(cur.bg)),
		ui.Text(lines):area(inner):bg(cur.bg),
	}
end

local preview_preset = function(idx)
	local pr = P.PRESETS[idx]
	if not pr then return end
	local base = P.reload()
	local clone = {}
	for k, v in pairs(base) do clone[k] = v end
	clone.preset = pr.id
	clone.accent = pr.accent
	clone.accent_bright = nil
	clone.accent_tint = nil
	clone.on_accent = nil
	-- Trigger live preview in sync VM by blending via palette helper
	local r, g, b = P.hex_to_rgb(pr.accent)
	local br, bg, bb = P.hex_to_rgb(clone.bg)
	local function hex(x, y, z)
		return string.format("#%02x%02x%02x", math.floor(x + 0.5), math.floor(y + 0.5), math.floor(z + 0.5))
	end
	clone.accent_bright = hex(r + (255 - r) * 0.22, g + (255 - g) * 0.22, b + (255 - b) * 0.22)
	clone.accent_tint = hex(br + (r - br) * 0.11, bg + (g - bg) * 0.11, bb + (b - bb) * 0.11)
	local lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
	clone.on_accent = lum >= 0.45 and clone.bg or "#ffffff"
	_G.YAZI_PALETTE_CACHE = clone
end

local open_menu = ya.sync(function(state)
	local cur = P.reload()
	local cursor = 1
	for i, pr in ipairs(P.PRESETS) do
		if pr.id == cur.preset then
			cursor = i
			break
		end
	end
	_G.YAZI_THEME_MENU = { cursor = cursor, saved_preset = cur.preset }

	if state.modal_id then
		Modal:children_remove(state.modal_id)
	end
	state.modal_id = Modal:children_add(ThemeMenu, 1000)
	ui.render()
end)

local close_menu = ya.sync(function(state, restore)
	if state.modal_id then
		Modal:children_remove(state.modal_id)
		state.modal_id = nil
	end
	_G.YAZI_THEME_MENU = nil
	if restore then
		P.reload()
	end
	ui.render()
end)

local move_cursor = ya.sync(function(_, delta)
	local st = _G.YAZI_THEME_MENU
	if not st then return end
	st.cursor = ((st.cursor - 1 + delta) % #P.PRESETS) + 1
	preview_preset(st.cursor)
	ui.render()
end)

local apply_spec = ya.sync(function(_, spec)
	local target = spec
	if not target then
		local st = _G.YAZI_THEME_MENU
		local pr = st and P.PRESETS[st.cursor]
		target = pr and pr.id
	end
	if not target then return end
	local p, label = P.apply(target)
	if not p then
		ya.notify { title = "Theme Picker", content = tostring(label), timeout = 4, level = "error" }
		P.reload()
	else
		ya.notify {
			title = "Yazi Theme Updated",
			content = label .. " — Lua UI updated live; reopen Yazi for core theme.toml",
			timeout = 3.5,
		}
	end
	ui.render()
end)

local M = {}

function M:entry()
	open_menu()

	while true do
		local idx = ya.which { cands = KEYS, silent = true }
		local cand = idx and KEYS[idx]
		if not cand or cand.run == "quit" then
			close_menu(true)
			return
		elseif cand.run == "down" then
			move_cursor(1)
		elseif cand.run == "up" then
			move_cursor(-1)
		elseif cand.run == "apply" then
			apply_spec(nil)
			close_menu(false)
			return
		elseif cand.run == "pick" then
			local pr = P.PRESETS[cand.idx]
			if pr then
				apply_spec(pr.id)
			end
			close_menu(false)
			return
		elseif cand.run == "custom" then
			close_menu(true)
			local val, event = ya.input {
				title = "Custom Accent Hex (e.g. #00e5ff):",
				pos = { "top-center", y = 3, w = 44 },
			}
			if event == 1 and val and val ~= "" then
				apply_spec(val)
			end
			return
		end
	end
end

return M
