local HOME = os.getenv("HOME") or ""
local P = require("palette")

local M = {}

local function run_fzf(mode)
	local is_dirs = (mode == "dirs")
	local label = is_dirs and " GLOBAL FOLDERS (~) " or " GLOBAL INDEXED SEARCH (plocate) "
	local header = is_dirs
		and "Type to fuzzy-search any folder under ~ (live via fd) • Enter to jump • Esc to cancel"
		or  "Type to search ENTIRE PC (<5ms via plocate index) • Enter to jump • Esc to cancel"

	-- Build producer command
	local sh_cmd
	if is_dirs then
		sh_cmd = string.format(
			"fd --type d --hidden --follow --exclude .git --exclude node_modules --exclude .cache --exclude .snapshots --exclude .local/share/Trash --exclude .local/share/Steam --exclude .var . %q 2>/dev/null",
			HOME
		)
	else
		-- Show HOME results first, then the rest of the indexed filesystem
		sh_cmd = string.format(
			"{ plocate %q 2>/dev/null; plocate '' 2>/dev/null | grep -v '^%s'; }",
			HOME,
			HOME:gsub("([^%w/])", "\\%1")
		)
	end

	local c = P.reload()
	local ar, ag, ab = P.hex_to_rgb(c.accent)
	local dr, dg, db = P.hex_to_rgb(c.text_dim)
	local rr, rg, rb = P.hex_to_rgb(c.danger)

	local preview_cmd = string.format([[
p={}
if [ -d "$p" ]; then
  printf '\033[1;38;2;%d;%d;%dm[DIR]\033[0m  %%s\n\033[38;2;%d;%d;%dm────────────────────────────────────────────────────────────\033[0m\n' "$p"
  ls -la --color=always "$p" 2>/dev/null | head -n 18
elif [ -f "$p" ]; then
  printf '\033[1;38;2;%d;%d;%dm[FILE]\033[0m %%s\n\033[38;2;%d;%d;%dm────────────────────────────────────────────────────────────\033[0m\n' "$p"
  file -b "$p" 2>/dev/null
  ls -lh "$p" 2>/dev/null | awk '{print "Size: " $5 "   Modified: " $6 " " $7 " " $8 "   Perms: " $1}'
else
  printf '\033[38;2;%d;%d;%dmPath no longer exists on disk (run updatedb to refresh index)\033[0m\n%%s\n' "$p"
fi
]], ar, ag, ab, dr, dg, db, ar, ag, ab, dr, dg, db, rr, rg, rb)

	local fzf_cmd = string.format(
		"%s | fzf --no-multi --layout=reverse --border=rounded --border-label=%q --border-label-pos=3 "
			.. "--margin=4%%,6%% --padding=1,2 --prompt='❯ ' --pointer='▶' --header=%q "
			.. "--preview=%q --preview-window=down:7:wrap:border-top --preview-label=' INFO & PREVIEW ' --preview-label-pos=3 "
			.. "--color=%q",
		sh_cmd,
		label,
		header,
		preview_cmd,
		P.fzf_colors(c)
	)

	local child, err = Command("sh")
		:arg({ "-c", fzf_cmd })
		:stdin(Command.INHERIT)
		:stdout(Command.PIPED)
		:spawn()

	if not child then
		return nil, "Failed to start global search: " .. tostring(err)
	end

	local output, wait_err = child:wait_with_output()
	if not output then
		return nil, "Failed to read global search output: " .. tostring(wait_err)
	end
	if not output.status.success then
		return nil, nil
	end

	local chosen = output.stdout:match("^([^\r\n]+)")
	return chosen, nil
end

function M:entry(job)
	local mode = (job and job.args and job.args[1]) or "all"

	local permit = ui.hide()
	local chosen, err = run_fzf(mode)
	permit:drop()

	if err then
		return ya.notify { title = "Global Search", content = err, timeout = 5, level = "error" }
	end
	if not chosen or chosen == "" then
		return
	end

	local url = Url(chosen)
	local cha = fs.cha(url)
	if not cha then
		return ya.notify {
			title = "Global Search",
			content = "Path not found on disk (index may be stale): " .. chosen,
			timeout = 4,
			level = "warn",
		}
	end

	if cha.is_dir then
		ya.emit("cd", { url, raw = true })
	else
		ya.emit("reveal", { url, raw = true })
	end
end

return M
