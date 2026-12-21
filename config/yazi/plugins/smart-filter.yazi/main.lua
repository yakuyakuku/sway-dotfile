local P = require("palette")

local CARD_W = 64
local CARD_H = 11

local FilterGuide = { _id = "filter_guide" }

function FilterGuide:new(area)
	return setmetatable({ _area = area }, { __index = self })
end

function FilterGuide:reflow()
	return { self }
end

function FilterGuide:redraw()
	local c = P.get()
	local w = math.min(CARD_W, self._area.w - 2)
	local h = math.min(CARD_H, math.max(0, self._area.h - 6))
	if w < 24 or h < 6 then
		return {}
	end

	local function badge(text)
		return ui.Span(" " .. text .. " "):fg(c.accent):bg(c.accent_tint):bold()
	end
	local function keycap(text)
		return ui.Span(" " .. text .. " "):fg(c.on_accent):bg(c.accent):bold()
	end
	local function dim(text)
		return ui.Span(text):fg(c.text_dim)
	end
	local function label(text)
		return ui.Span(text):fg(c.text)
	end

	local x = self._area.x + math.floor((self._area.w - w) / 2)
	local y = self._area.y + 5 -- sits directly below the top-center input box (y=2, h=3)
	local rect = ui.Rect { x = x, y = y, w = w, h = h }
	local inner = rect:pad(ui.Pad(1, 2, 1, 2))

	local lines = {
		ui.Line { ui.Span("REGEX PATTERNS"):fg(c.accent):bold(), dim("   (case-insensitive unless UPPERCASE)") },
		ui.Line { badge(".png$"),              dim("               "), label("All PNG files") },
		ui.Line { badge("\\.(jpg|png|webp)$"), dim("   "),             label("Multiple extensions") },
		ui.Line { badge("^IMG_"),              dim("               "), label("Starts with \"IMG_\"") },
		ui.Line { badge("invoice"),            dim("             "),   label("Contains \"invoice\"") },
		ui.Line { dim(string.rep("─", math.max(1, inner.w))) },
		ui.Line { ui.Span("WORKFLOW"):fg(c.accent):bold() },
		ui.Line {
			keycap("Ctrl+a"), label(" Select matches   "),
			keycap("y"), dim("/"), keycap("x"), dim("/"), keycap("d"), label(" Copy / Cut / Trash"),
		},
		ui.Line {
			keycap("f"), dim(" → "), keycap("Enter"), label(" Clear filter   "),
			keycap("Esc"), label(" Cancel"),
		},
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

local show_guide = ya.sync(function(state)
	if state.modal_id then
		Modal:children_remove(state.modal_id)
	end
	state.modal_id = Modal:children_add(FilterGuide, 1000)
	ui.render()
end)

local hide_guide = ya.sync(function(state)
	if state.modal_id then
		Modal:children_remove(state.modal_id)
		state.modal_id = nil
		ui.render()
	end
end)

local M = {}

function M:entry()
	show_guide()

	local input = ya.input {
		title = "Filter:",
		pos = { "top-center", y = 2, w = CARD_W },
		realtime = true,
		debounce = 0.05,
	}

	while true do
		local value, event = input:recv()
		if not value then
			break
		elseif event == 1 then
			ya.emit("filter_do", { value, smart = true, done = true })
			break
		elseif event == 2 then
			ya.emit("filter_do", { "", smart = true, done = true })
			break
		elseif event == 3 then
			ya.emit("filter_do", { value, smart = true })
		end
	end

	hide_guide()
end

return M
