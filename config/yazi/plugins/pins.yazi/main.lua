--- @sync entry

local function pins_file()
	return os.getenv("HOME") .. "/.config/yazi/pins.conf"
end

local function trim(s)
	return (s:gsub("^%s+", ""):gsub("%s+$", ""))
end

local function basename(path)
	if path == "/" then
		return "Root"
	end
	path = path:gsub("/+$", "")
	return path:match("([^/]+)$") or path
end

return {
	entry = function(_, job)
		local cwd = tostring(cx.active.current.cwd):gsub("/+$", "")
		if cwd == "" then
			cwd = "/"
		end

		local fpath = pins_file()
		local lines = {}
		local found = false
		local fh = io.open(fpath, "r")
		if fh then
			for line in fh:lines() do
				local t = trim(line)
				if t ~= "" and t:sub(1, 1) ~= "#" then
					local parts = {}
					for p in (t .. "|"):gmatch("([^|]*)|") do
						parts[#parts + 1] = p
					end
					local p_path = (parts[4] or ""):gsub("/+$", "")
					if p_path == "" then p_path = "/" end
					if p_path == cwd then
						found = true
					else
						lines[#lines + 1] = line
					end
				else
					lines[#lines + 1] = line
				end
			end
			fh:close()
		end

		local label = basename(cwd)
		if not found then
			lines[#lines + 1] = string.format("*|󰉋|%s|%s", label, cwd)
		end

		local out = io.open(fpath, "w")
		if out then
			for _, l in ipairs(lines) do
				out:write(l .. "\n")
			end
			out:close()
		end

		_G.YAZI_PINS_CACHE = nil
		ui.render()
		ya.notify {
			title = "Yazi Pins",
			content = found and ("Unpinned: " .. label) or ("Pinned: " .. label),
			timeout = 2.5,
			level = "info",
		}
	end,
}
