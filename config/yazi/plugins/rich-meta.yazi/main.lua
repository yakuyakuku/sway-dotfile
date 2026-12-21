--- @sync seek

local M = {}

local MAGICK_SUBTYPES = {
	avif = true, hei = true, heic = true, heif = true,
	["heif-sequence"] = true, ["heic-sequence"] = true,
	jxl = true, tiff = true, ["canon-cr2"] = true,
	["adobe.photoshop"] = true,
}

local ARCHIVE_MIMES = {
	["application/zip"] = true,
	["application/x-7z-compressed"] = true,
	["application/x-rar"] = true,
	["application/vnd.rar"] = true,
	["application/x-tar"] = true,
	["application/gzip"] = true,
	["application/x-gzip"] = true,
	["application/x-bzip2"] = true,
	["application/x-xz"] = true,
	["application/zstd"] = true,
	["application/x-iso9660-image"] = true,
	["application/java-archive"] = true,
}

local TEXT_APP_MIMES = {
	["application/json"] = true,
	["application/javascript"] = true,
	["application/xml"] = true,
	["application/toml"] = true,
	["application/yaml"] = true,
	["application/x-yaml"] = true,
	["application/x-shellscript"] = true,
	["application/x-sh"] = true,
	["application/x-subrip"] = true,
	["application/x-ndjson"] = true,
	["application/sql"] = true,
	["application/graphql"] = true,
	["inode/x-empty"] = true,
}

local SKIP_EXIF_GROUPS = {
	ExifTool = true,
	System = true,
}

local SKIP_EXIF_KEYS = {
	FileType = true,
	FileTypeExtension = true,
	ImageWidth = true,
	ImageHeight = true,
}

local SKIP_MEDIA_KEYS = {
	["Complete name"] = true,
	["CompleteName_Last"] = true,
}

local HIGHLIGHT_KEYS = {
	Format = true,
	["MIME Type"] = true,
	MIMEType = true,
	Encoding = true,
	["Line Endings"] = true,
	Lines = true,
	Pages = true,
	["Page size"] = true,
	["Archive Type"] = true,
	Entries = true,
	Dimensions = true,
	ImageSize = true,
	Megapixels = true,
	Width = true,
	Height = true,
	Duration = true,
	["Overall bit rate"] = true,
	["Bit rate"] = true,
	AudioBitrate = true,
	["Channel(s)"] = true,
	["Sampling rate"] = true,
	["Frame rate"] = true,
	["Color space"] = true,
	["Bit depth"] = true,
	Title = true,
	Artist = true,
	Performer = true,
	Album = true,
	Track = true,
	Shebang = true,
}

-- Sync bridge to _G.RICH_META (shared with init.lua's Preview:scroll)
local sync_scroll_state = ya.sync(function(_, url_str, split_y, top_max, meta_max, default_zone)
	local st = _G.RICH_META
	if not st then
		st = { top_skip = 0, meta_skip = 0, top_max = 0, meta_max = 0, last_zone = "meta" }
		_G.RICH_META = st
	end
	if st.url ~= url_str then
		st.url = url_str
		st.top_skip = 0
		st.meta_skip = 0
		st.last_zone = default_zone or "meta"
	end
	st.split_y = split_y
	st.top_max = top_max
	st.meta_max = meta_max
	st.top_skip = ya.clamp(0, st.top_skip, top_max)
	st.meta_skip = ya.clamp(0, st.meta_skip, meta_max)
	return st.top_skip, st.meta_skip
end)

local function is_text_mime(mime)
	if not mime or mime == "" then
		return false
	end
	return mime:find("^text/") ~= nil
		or TEXT_APP_MIMES[mime] == true
		or mime:find("%+xml$") ~= nil
		or mime:find("%+json$") ~= nil
end

local function is_media_mime(mime)
	if not mime then
		return false
	end
	return mime:find("^image/") ~= nil
		or mime:find("^video/") ~= nil
		or mime:find("^audio/") ~= nil
end

local function humanize_key(k)
	if not k:find(" ") then
		k = k:gsub("([a-z0-9])([A-Z])", "%1 %2")
		k = k:gsub("([A-Z]+)([A-Z][a-z])", "%1 %2")
	end
	return k
end

local function trim(s)
	return (s:gsub("^%s+", ""):gsub("%s+$", ""))
end

local function utf8_slice(s, max_chars)
	local len = utf8.len(s)
	if not len then
		if #s <= max_chars then
			return s, ""
		end
		return s:sub(1, max_chars), s:sub(max_chars + 1)
	end
	if len <= max_chars then
		return s, ""
	end
	local cut = utf8.offset(s, max_chars + 1)
	if not cut then
		return s, ""
	end
	return s:sub(1, cut - 1), s:sub(cut)
end

local function run_cmd_stdout(bin, args)
	local out = Command(bin):arg(args):output()
	if out and out.status.success then
		return out.stdout or ""
	end
	return ""
end

local function fmt_commas(n)
	local s = tostring(math.floor(n))
	return s:reverse():gsub("(%d%d%d)", "%1,"):reverse():gsub("^,", "")
end

local function short_sha256(file_path, file_size)
	if file_size and file_size > 20 * 1024 * 1024 then
		return nil
	end
	local out = run_cmd_stdout("sha256sum", { file_path })
	local hash = out:match("^(%x+)")
	if hash and #hash >= 16 then
		return hash:sub(1, 16) .. "…"
	end
	return nil
end

local function inspect_text_stats(file_path, file_size)
	local f = io.open(file_path, "rb")
	if not f then
		return nil
	end
	local data = f:read(math.min(file_size or (2 * 1024 * 1024), 2 * 1024 * 1024)) or ""
	f:close()

	local lines, crlf = 0, 0
	for _ in data:gmatch("\r\n") do
		crlf = crlf + 1
	end
	for _ in data:gmatch("\n") do
		lines = lines + 1
	end
	local lf_only = lines - crlf
	if #data > 0 and data:sub(-1) ~= "\n" then
		lines = lines + 1
	end

	local words = 0
	for _ in data:gmatch("%S+") do
		words = words + 1
	end

	local endings = "None (single line)"
	if crlf > 0 and lf_only > 0 then
		endings = "Mixed (LF + CRLF)"
	elseif crlf > 0 then
		endings = "CRLF (Windows)"
	elseif lf_only > 0 then
		endings = "LF (Unix)"
	end

	local first_line = data:match("^([^\r\n]+)") or ""
	local shebang = first_line:sub(1, 2) == "#!" and first_line or nil

	return {
		lines = lines,
		words = words,
		chars = utf8.len(data) or #data,
		endings = endings,
		shebang = shebang,
		truncated = (file_size or 0) > 2 * 1024 * 1024,
	}
end

local function build_metadata_text(file_path, mime, file_size)
	local sections = {}
	local sec_map = {}

	local function add_section(name)
		local upper = name:upper()
		if not sec_map[upper] then
			local sec = { name = upper, rows = {}, seen = {} }
			sec_map[upper] = sec
			sections[#sections + 1] = sec
		end
		return sec_map[upper]
	end

	local function add_row(sec, k, v)
		k = trim(tostring(k or ""))
		v = trim(tostring(v or ""))
		if k == "" or v == "" then
			return
		end
		local norm = k:lower():gsub("[%s_%-%/%(%)]+", "")
		if sec.seen[norm] then
			return
		end
		sec.seen[norm] = true
		sec.rows[#sec.rows + 1] = { k, v }
	end

	local gen = add_section("GENERAL")
	if mime and mime ~= "" then
		add_row(gen, "MIME Type", mime)
	end
	if file_size then
		add_row(gen, "File Size", string.format("%s (%s B)", ya.readable_size(file_size), fmt_commas(file_size)))
	end

	if is_media_mime(mime) then
		local mi = run_cmd_stdout("mediainfo", { file_path })
		if mi ~= "" then
			local cur_sec = nil
			for line in mi:gmatch("[^\r\n]+") do
				local k, v = line:match("^(.-)%s+:%s+(.+)$")
				if k and v then
					k = trim(k)
					if cur_sec and not SKIP_MEDIA_KEYS[k] then
						add_row(cur_sec, k, v)
					end
				else
					local heading = trim(line)
					if heading ~= "" then
						cur_sec = add_section(heading)
					end
				end
			end
		end
	elseif mime == "application/pdf" then
		local pi = run_cmd_stdout("pdfinfo", { file_path })
		if pi ~= "" then
			local pdf_sec = add_section("PDF DOCUMENT")
			for line in pi:gmatch("[^\r\n]+") do
				local k, v = line:match("^([^:]+):%s*(.+)$")
				if k and v then
					add_row(pdf_sec, k, v)
				end
			end
		end
	elseif ARCHIVE_MIMES[mime] then
		local info = run_cmd_stdout("7z", { "l", "-slt", file_path })
		if info ~= "" then
			local arc_sec = add_section("ARCHIVE INFO")
			local entries = 0
			local in_header = true
			for line in info:gmatch("[^\r\n]+") do
				if line:match("^%-%-%-%-%-%-") then
					in_header = false
				elseif in_header then
					local k, v = line:match("^([%w%s]+)%s*=%s*(.+)$")
					if k and v and trim(k) ~= "Path" then
						add_row(arc_sec, k, v)
					end
				else
					if line:match("^Path%s*=") then
						entries = entries + 1
					end
				end
			end
			if entries > 0 then
				add_row(arc_sec, "Entries", string.format("%s item(s)", fmt_commas(entries)))
			end
		end
	elseif is_text_mime(mime) then
		local fdesc = trim(run_cmd_stdout("file", { "-b", file_path }))
		local enc = trim(run_cmd_stdout("file", { "-b", "--mime-encoding", file_path }))
		if fdesc ~= "" then
			add_row(gen, "Description", fdesc)
		end
		if enc ~= "" then
			add_row(gen, "Encoding", enc)
		end
		local stats = inspect_text_stats(file_path, file_size)
		if stats then
			local tsec = add_section("TEXT / CODE STATS")
			local suffix = stats.truncated and " (first 2 MiB)" or ""
			add_row(tsec, "Lines", fmt_commas(stats.lines) .. suffix)
			add_row(tsec, "Words", fmt_commas(stats.words) .. suffix)
			add_row(tsec, "Characters", fmt_commas(stats.chars) .. suffix)
			add_row(tsec, "Line Endings", stats.endings)
			if stats.shebang then
				add_row(tsec, "Shebang", stats.shebang)
			end
		end
		local h256 = short_sha256(file_path, file_size)
		if h256 then
			add_row(gen, "SHA-256", h256)
		end
	else
		local fdesc = trim(run_cmd_stdout("file", { "-b", file_path }))
		local enc = trim(run_cmd_stdout("file", { "-b", "--mime-encoding", file_path }))
		if fdesc ~= "" then
			add_row(gen, "Description", fdesc)
		end
		if enc ~= "" then
			add_row(gen, "Encoding", enc)
		end
		local h256 = short_sha256(file_path, file_size)
		if h256 then
			add_row(gen, "SHA-256", h256)
		end
		local mi = run_cmd_stdout("mediainfo", { file_path })
		if mi ~= "" then
			local cur_sec = nil
			for line in mi:gmatch("[^\r\n]+") do
				local k, v = line:match("^(.-)%s+:%s+(.+)$")
				if k and v then
					k = trim(k)
					if cur_sec and not SKIP_MEDIA_KEYS[k] then
						add_row(cur_sec, k, v)
					end
				else
					local heading = trim(line)
					if heading ~= "" then
						cur_sec = add_section(heading)
					end
				end
			end
		end
	end

	if not is_text_mime(mime) then
		local et = run_cmd_stdout("exiftool", { "-G1", "-s", file_path })
		if et ~= "" then
			for line in et:gmatch("[^\r\n]+") do
				local grp, raw_k, v = line:match("^%[([^%]]+)%]%s+(%S+)%s*:%s*(.+)$")
				if grp and raw_k and v and not SKIP_EXIF_GROUPS[grp] and not SKIP_EXIF_KEYS[raw_k] then
					local k = humanize_key(raw_k)
					local target_sec
					if grp == "File" or grp == "Composite" then
						target_sec = add_section("TECHNICAL & DETAILS")
					else
						target_sec = add_section("EXIF / " .. grp)
					end
					add_row(target_sec, k, v)
				end
			end
		end
	end

	local out = {}
	for _, sec in ipairs(sections) do
		if #sec.rows > 0 then
			out[#out + 1] = "S\t" .. sec.name
			for _, r in ipairs(sec.rows) do
				out[#out + 1] = "R\t" .. r[1]:gsub("[\r\n\t]", " ") .. "\t" .. r[2]:gsub("[\r\n\t]", " ")
			end
		end
	end
	return table.concat(out, "\n")
end

local function ensure_preview_image(job, cache_img)
	local cha = cache_img and fs.cha(cache_img)
	if cha and cha.len > 0 then
		return true
	end

	local mime = job.mime or ""
	local file_path = tostring(job.file.path or job.file.url)
	local no_skip = { skip = 0, file = job.file, args = job.args, area = job.area }

	if mime:find("^image/") then
		local sub = mime:match("^image/(.+)$") or ""
		local mod = (sub == "svg+xml") and "svg" or (MAGICK_SUBTYPES[sub] and "magick" or "image")
		return require(mod):preload(no_skip)
	elseif mime:find("^video/") then
		return require("video"):preload(no_skip)
	elseif mime == "application/pdf" then
		return require("pdf"):preload(no_skip)
	elseif mime:find("^audio/") and cache_img then
		local out = Command("ffmpeg"):arg({
			"-y", "-v", "error",
			"-i", file_path,
			"-an", "-vcodec", "mjpeg",
			"-frames:v", "1",
			tostring(cache_img),
		}):output()
		if out and out.status.success then
			local c = fs.cha(cache_img)
			if c and c.len > 0 then
				return true
			end
			fs.remove("file", cache_img)
		end
		return true
	end

	return true
end

function M:preload(job)
	local no_skip = { file = job.file, skip = 0, args = job.args, area = job.area }
	local cache_img = ya.file_cache(no_skip)
	if not cache_img then
		return true
	end

	ensure_preview_image(job, cache_img)

	local meta_path = tostring(cache_img) .. "_richmeta2.txt"
	if not fs.cha(Url(meta_path)) then
		local file_path = tostring(job.file.path or job.file.url)
		local cha = job.file.cha
		local fsize = cha and cha.len or nil
		local text = build_metadata_text(file_path, job.mime or "", fsize)
		local f = io.open(meta_path, "w")
		if f then
			f:write(text)
			f:close()
		end
	end

	return true
end

local P = require("palette")

local function make_section_header(title, width, right_hint)
	local c = P.get()
	local left_txt = " ▸ " .. title .. " "
	local left_len = utf8.len(left_txt) or #left_txt
	local right_txt = right_hint and (" " .. right_hint .. " ") or ""
	local right_len = utf8.len(right_txt) or #right_txt
	local rule_len = math.max(1, width - left_len - right_len - 1)
	local spans = {
		ui.Span(" ▸ "):fg(c.accent):bold(),
		ui.Span(title .. " "):fg(c.text):bold(),
		ui.Span(string.rep("─", rule_len)):fg(c.border),
	}
	if right_txt ~= "" then
		spans[#spans + 1] = ui.Span(right_txt):fg(c.text_muted)
	end
	return ui.Line(spans)
end

local function build_text_body_lines(file_path, mime, width)
	local c = P.get()
	local max_lines = 500
	local content_w = math.max(10, width - 8)
	local raw_lines = {}

	if mime == "application/json" then
		local pretty = run_cmd_stdout("jq", { ".", file_path })
		if pretty ~= "" then
			for l in pretty:gmatch("([^\r\n]*)\r?\n?") do
				raw_lines[#raw_lines + 1] = l
				if #raw_lines >= max_lines then
					break
				end
			end
		end
	end

	if #raw_lines == 0 then
		local f = io.open(file_path, "r")
		if not f then
			return { ui.Line { ui.Span("   (Cannot read file)"):fg(c.danger) } }
		end
		for _ = 1, max_lines do
			local l = f:read("*l")
			if not l then
				break
			end
			raw_lines[#raw_lines + 1] = l
		end
		f:close()
	end

	if #raw_lines == 0 then
		return { ui.Line { ui.Span("   (Empty file)"):fg(c.text_dim):italic() } }
	end

	local lines = {}
	for i, l in ipairs(raw_lines) do
		local clean_l = l:gsub("\t", "  "):gsub("[%z\1-\8\11\12\14-\31]", " ")
		local disp = utf8_slice(clean_l, content_w)
		lines[i] = ui.Line {
			ui.Span(string.format("%4d ", i)):fg(c.text_faint),
			ui.Span("│ "):fg(c.border_modal),
			ui.Span(disp):fg(c.text),
		}
	end
	return lines
end

local function build_archive_body_lines(file_path, width)
	local c = P.get()
	local max_lines = 500
	local out = run_cmd_stdout("7z", { "l", "-ba", file_path })
	local lines = {}
	local max_w = math.max(10, width - 4)
	for l in out:gmatch("[^\r\n]+") do
		local attr, sz, name = l:match("^%S+%s+%S+%s+(%S+)%s+(%d*)%s+%d*%s+(.+)$")
		if name then
			if #lines >= max_lines then
				break
			end
			local is_d = attr:sub(1, 1) == "D"
			local icon = is_d and " " or "󰈔 "
			local sz_num = tonumber(sz)
			local sz_str = (not is_d and sz_num) and ("  " .. ya.readable_size(sz_num)) or ""
			local disp_name = utf8_slice(name, math.max(8, max_w - #sz_str - 3))
			lines[#lines + 1] = ui.Line {
				ui.Span("   " .. icon):fg(is_d and c.accent or c.text_dim),
				ui.Span(disp_name):fg(is_d and c.accent or c.text),
				ui.Span(sz_str):fg(c.text_dim),
			}
		end
	end
	if #lines == 0 then
		lines[1] = ui.Line { ui.Span("   (Empty or encrypted archive)"):fg(c.text_dim):italic() }
	end
	return lines
end

local function build_hex_body_lines(file_path, width)
	local c = P.get()
	local f = io.open(file_path, "rb")
	if not f then
		return { ui.Line { ui.Span("   (Cannot read binary data)"):fg(c.danger) } }
	end
	local bytes_per_row = width >= 72 and 16 or 8
	local data = f:read(bytes_per_row * 128) or ""
	f:close()

	if #data == 0 then
		return { ui.Line { ui.Span("   (0-byte file)"):fg(c.text_dim):italic() } }
	end

	local lines = {}
	for off = 0, #data - 1, bytes_per_row do
		local hex_parts = {}
		local asc_parts = {}
		for j = 1, bytes_per_row do
			local b = data:byte(off + j)
			if b then
				hex_parts[j] = string.format("%02x", b)
				asc_parts[j] = (b >= 32 and b <= 126) and string.char(b) or "."
			else
				hex_parts[j] = "  "
				asc_parts[j] = " "
			end
		end
		lines[#lines + 1] = ui.Line {
			ui.Span(string.format(" %06x ", off)):fg(c.text_faint),
			ui.Span("│ "):fg(c.border_modal),
			ui.Span(table.concat(hex_parts, " ")):fg(c.text_mid),
			ui.Span(" │ "):fg(c.border_modal),
			ui.Span(table.concat(asc_parts)):fg(c.accent_bright),
		}
	end
	return lines
end

local function format_meta_lines(raw, width)
	local c = P.get()
	local lines = {}
	local key_w = math.min(22, math.max(14, math.floor(width * 0.36)))
	local val_w = math.max(10, width - key_w - 5)

	for entry in raw:gmatch("[^\n]+") do
		local kind = entry:sub(1, 1)
		if kind == "S" then
			local title = entry:sub(3)
			if #lines > 0 then
				lines[#lines + 1] = ui.Line("")
			end
			lines[#lines + 1] = make_section_header(title, width)
		elseif kind == "R" then
			local k, v = entry:match("^R\t([^\t]+)\t(.+)$")
			if k and v then
				local k_len = utf8.len(k) or #k
				local k_disp = k
				if k_len > key_w then
					local head = utf8_slice(k, key_w - 1)
					k_disp = head .. "…"
					k_len = key_w
				end
				local pad = string.rep(" ", math.max(1, key_w - k_len))
				local val_style = HIGHLIGHT_KEYS[k] and ui.Style():fg(c.text_bright):bold() or ui.Style():fg(c.text_mid)

				local v_len = utf8.len(v) or #v
				if v_len <= val_w then
					lines[#lines + 1] = ui.Line {
						ui.Span("   " .. k_disp .. pad):fg(c.text_muted),
						ui.Span("│ "):fg(c.border),
						ui.Span(v):style(val_style),
					}
				else
					local rest = v
					local first = true
					while #rest > 0 do
						local chunk, tail = utf8_slice(rest, val_w)
						rest = tail
						if first then
							lines[#lines + 1] = ui.Line {
								ui.Span("   " .. k_disp .. pad):fg(c.text_dim),
								ui.Span("│ "):fg(c.border_modal),
								ui.Span(chunk):style(val_style),
							}
							first = false
						else
							lines[#lines + 1] = ui.Line {
								ui.Span("   " .. string.rep(" ", key_w)):fg(c.text_dim),
								ui.Span("│ "):fg(c.border_modal),
								ui.Span(chunk):style(val_style),
							}
						end
					end
				end
			end
		end
	end

	return lines
end

local function slice_with_indicator(all_lines, skip, avail_h, hint_label)
	local c = P.get()
	local visible = {}
	local has_more = (skip + avail_h) < #all_lines
	local slice_h = has_more and math.max(1, avail_h - 1) or avail_h
	for i = skip + 1, math.min(#all_lines, skip + slice_h) do
		visible[#visible + 1] = all_lines[i]
	end
	if has_more then
		local rem = #all_lines - (skip + slice_h)
		visible[#visible + 1] = ui.Line {
			ui.Span(" ↓ "):fg(c.accent):bold(),
			ui.Span(string.format("%s (+%d more)", hint_label, rem)):fg(c.text_muted):italic(),
		}
	end
	return visible
end

function M:peek(job)
	P.reload()
	local start = os.clock()
	ya.sleep(math.max(0, rt.preview.image_delay / 1000 + start - os.clock()))

	self:preload(job)

	local mime = job.mime or ""
	local file_path = tostring(job.file.path or job.file.url)
	local url_str = tostring(job.file.url)
	local no_skip = { file = job.file, skip = 0, args = job.args, area = job.area }
	local cache_img = ya.file_cache(no_skip)
	local meta_path = cache_img and (tostring(cache_img) .. "_richmeta2.txt") or nil

	local raw = ""
	if meta_path then
		local f = io.open(meta_path, "r")
		if f then
			raw = f:read("*all") or ""
			f:close()
		end
	end

	local meta_lines = format_meta_lines(raw, job.area.w)
	local img_cha = cache_img and fs.cha(cache_img)
	local has_img = img_cha and img_cha.len > 0 and (is_media_mime(mime) or mime == "application/pdf")

	-- Case 1: Visual preview on top (Image / Video / PDF / Audio with cover) + scrollable metadata below
	if has_img then
		local max_img_h = math.max(6, math.floor(job.area.h * 0.45))
		local rect = ya.image_show(cache_img, ui.Rect {
			x = job.area.x,
			y = job.area.y,
			w = job.area.w,
			h = max_img_h,
		})
		local img_h = rect and (rect.h + 1) or 0
		local meta_h = math.max(1, job.area.h - img_h)
		local meta_max = math.max(0, #meta_lines - meta_h)
		local _, meta_skip = sync_scroll_state(url_str, job.area.y + img_h, 0, meta_max, "meta")

		local visible = slice_with_indicator(meta_lines, meta_skip, meta_h, "Scroll / Shift+J")
		ya.preview_widget(job, {
			ui.Text(visible):area(ui.Rect {
				x = job.area.x,
				y = job.area.y + img_h,
				w = job.area.w,
				h = meta_h,
			}),
		})
		return
	end

	-- Case 2: Media without image (e.g. MP3 without cover art) -> full-height scrollable metadata
	if is_media_mime(mime) then
		local meta_h = math.max(1, job.area.h)
		local meta_max = math.max(0, #meta_lines - meta_h)
		local _, meta_skip = sync_scroll_state(url_str, job.area.y, 0, meta_max, "meta")

		local visible = slice_with_indicator(meta_lines, meta_skip, meta_h, "Scroll / Shift+J")
		ya.preview_widget(job, {
			ui.Text(visible):area(job.area),
		})
		return
	end

	-- Case 3: Dual independently-scrollable split panes (Text / Code / Archive / Binary)
	-- Hover top half to scroll content preview; hover bottom half to scroll metadata!
	local top_title, top_body
	if is_text_mime(mime) then
		top_title = "CONTENT PREVIEW"
		top_body = build_text_body_lines(file_path, mime, job.area.w)
	elseif ARCHIVE_MIMES[mime] then
		top_title = "ARCHIVE CONTENTS"
		top_body = build_archive_body_lines(file_path, job.area.w)
	else
		top_title = "BINARY PREVIEW (HEX)"
		top_body = build_hex_body_lines(file_path, job.area.w)
	end

	local total_h = math.max(4, job.area.h)
	local top_h = math.max(3, math.floor(total_h * 0.52))
	local gap_h = total_h >= 8 and 1 or 0
	local meta_h = math.max(2, total_h - top_h - gap_h)

	local top_body_h = math.max(1, top_h - 1) -- 1 row for sticky header
	local top_max = math.max(0, #top_body - top_body_h)
	local meta_max = math.max(0, #meta_lines - meta_h)
	local split_y = job.area.y + top_h

	local top_skip, meta_skip = sync_scroll_state(url_str, split_y, top_max, meta_max, top_max > 0 and "top" or "meta")

	-- Build sticky top header with live scroll range indicator
	local top_hint = nil
	if top_max > 0 then
		local from_i = top_skip + 1
		local to_i = math.min(#top_body, top_skip + top_body_h)
		top_hint = string.format("%d-%d/%d ↕", from_i, to_i, #top_body)
	end
	local top_visible = { make_section_header(top_title, job.area.w, top_hint) }
	local top_body_slice = slice_with_indicator(top_body, top_skip, top_body_h, "Hover & scroll preview")
	for _, l in ipairs(top_body_slice) do
		top_visible[#top_visible + 1] = l
	end

	local meta_visible = slice_with_indicator(meta_lines, meta_skip, meta_h, "Hover & scroll metadata")

	ya.preview_widget(job, {
		ui.Text(top_visible):area(ui.Rect {
			x = job.area.x,
			y = job.area.y,
			w = job.area.w,
			h = top_h,
		}),
		ui.Text(meta_visible):area(ui.Rect {
			x = job.area.x,
			y = split_y + gap_h,
			w = job.area.w,
			h = meta_h,
		}),
	})
end

function M:seek(job)
	local h = cx.active.current.hovered
	if not h or h.url ~= job.file.url then
		return
	end
	local st = _G.RICH_META
	if st and st.url == tostring(h.url) then
		if st.last_zone == "top" and st.top_max > 0 then
			st.top_skip = ya.clamp(0, st.top_skip + job.units, st.top_max)
		elseif st.meta_max > 0 then
			st.meta_skip = ya.clamp(0, st.meta_skip + job.units, st.meta_max)
		elseif st.top_max > 0 then
			st.top_skip = ya.clamp(0, st.top_skip + job.units, st.top_max)
		end
		ya.emit("peek", { force = true, only_if = h.url })
	else
		ya.emit("peek", {
			math.max(0, cx.active.preview.skip + job.units),
			only_if = job.file.url,
		})
	end
end

return M
