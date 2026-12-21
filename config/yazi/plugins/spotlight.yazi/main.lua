local HOME = os.getenv("HOME") or ""
local P = require("palette")

-- ANSI helpers built dynamically from ~/.config/yazi/colors.conf
local function make_ansi()
	local c = P.reload()
	return {
		c    = c,
		YEL  = P.ansi_fg_escaped(c.accent, true),
		PILL = P.ansi_pill_escaped(c.accent, c.accent_tint),
		KEY  = P.ansi_pill_escaped(c.on_accent, c.accent),
		WHT  = P.ansi_fg_escaped(c.text, false),
		DIM  = P.ansi_fg_escaped(c.text_dim, false),
		RED  = P.ansi_fg_escaped(c.danger, true),
		RST  = "\\033[0m",
	}
end

local A = make_ansi()
local YEL, PILL, KEY, WHT, DIM, RED, RST = A.YEL, A.PILL, A.KEY, A.WHT, A.DIM, A.RED, A.RST

local function doc(cat, title, key, summary, tip, extra)
	local out = PILL .. " " .. cat .. " " .. RST .. "  " .. YEL .. title .. RST
		.. "   " .. KEY .. " " .. key .. " " .. RST .. "\\n"
		.. DIM .. "────────────────────────────────────────────────────────────────────────" .. RST .. "\\n"
		.. WHT .. summary .. RST .. "\\n"
	if tip and tip ~= "" then
		out = out .. "\\n" .. YEL .. "TIP: " .. RST .. WHT .. tip .. RST
	end
	if extra and extra ~= "" then
		out = out .. "\\n" .. DIM .. extra .. RST
	end
	return out
end

-- Smart selection helpers (run on sync UI thread to inspect current folder)
local select_same_ext = ya.sync(function()
	local folder = cx.active.current
	local hovered = folder.hovered
	if not hovered then
		return ya.notify { title = "Spotlight", content = "No hovered file", timeout = 3, level = "warn" }
	end
	if hovered.cha.is_dir then
		return ya.notify { title = "Spotlight", content = "Hovered item is a folder — use 'Select all folders only' instead", timeout = 3, level = "warn" }
	end
	local ext = hovered.url.ext
	if not ext or ext == "" then
		return ya.notify { title = "Spotlight", content = "Hovered file has no extension", timeout = 3, level = "warn" }
	end
	local target = ext:lower()
	local files = {}
	for i = 1, #folder.files do
		local f = folder.files[i]
		if not f.cha.is_dir and f.url.ext and f.url.ext:lower() == target then
			files[#files + 1] = f.url
		end
	end
	if #files > 0 then
		files.state = "on"
		ya.emit("toggle_all", files)
		ya.notify { title = "Spotlight", content = string.format("Selected %d .%s file(s)", #files, target), timeout = 3 }
	end
end)

local select_by_kind = ya.sync(function(_, want_dir)
	local folder = cx.active.current
	local files = {}
	for i = 1, #folder.files do
		local f = folder.files[i]
		if f.cha.is_dir == want_dir then
			files[#files + 1] = f.url
		end
	end
	if #files > 0 then
		files.state = "on"
		ya.emit("toggle_all", files)
		ya.notify {
			title = "Spotlight",
			content = string.format("Selected %d %s", #files, want_dir and "folder(s)" or "file(s)"),
			timeout = 3,
		}
	else
		ya.notify { title = "Spotlight", content = "No matching items in this folder", timeout = 3, level = "warn" }
	end
end)

local COMMANDS = {
	-- ═══ APPEARANCE ═══
	{
		cat = "Theme", key = "T", desc = "Change Yazi accent color / theme preset (live picker)",
		run = { { "plugin", { "theme-picker" } } },
		doc = doc("Theme", "Yazi Color & Theme Picker", "T",
			"Switch between 9 color presets with live preview, or type any custom #rrggbb hex color.",
			"Updates ~/.config/yazi/colors.conf and regenerates theme.toml automatically across all plugins.",
			"You can also run `yazi-color <preset|#hex>` from any terminal."),
	},

	-- ═══ SEARCH & JUMP ═══
	{
		cat = "Search", key = "Ctrl+p", desc = "GLOBAL indexed search across ENTIRE PC (plocate)",
		run = { { "plugin", { "global-search", "all" } } },
		doc = doc("Search", "Global Indexed Search (plocate)", "Ctrl+p",
			"Instantly fuzzy-searches EVERY file and folder on your entire machine using the plocate index (<5ms).",
			"Home (~) files appear first, followed by system paths. Shows live file/dir info preview below.",
			"Index auto-updates via plocate-updatedb.timer (or run 'sudo updatedb' anytime to refresh immediately)."),
	},
	{
		cat = "Search", key = "Ctrl+g", desc = "GLOBAL folder jump across ~ (live via fd)",
		run = { { "plugin", { "global-search", "dirs" } } },
		doc = doc("Search", "Global Folder Jump (live fd)", "Ctrl+g",
			"Fuzzy-searches EVERY directory under ~ in real time (even brand-new unindexed/unvisited folders!).",
			"Skips noisy folders like .cache, node_modules, .git, and Steam so results stay fast and clean.",
			"Press Enter to jump straight into the chosen folder (also auto-recorded into zoxide!)."),
	},
	{
		cat = "Search", key = "f", desc = "Filter files in current folder (live regex)",
		run = { { "plugin", { "smart-filter" } } },
		doc = doc("Search", "Live Regex Filter", "f",
			"Hides non-matching items in the current directory in real time using regex (smart-case).",
			"Examples:  .png$  (PNGs)  |  \\.(jpg|png|webp)$  (multi-ext)  |  ^IMG_  (prefix)  |  invoice  (contains)",
			"Follow with Ctrl+a to select all matches, then y/x/d. Press f then Enter to clear the filter."),
	},
	{
		cat = "Search", key = "z", desc = "Jump to any file or folder via fzf (recursive)",
		run = { { "plugin", { "fzf" } } },
		doc = doc("Search", "Fuzzy Jump (fzf)", "z",
			"Recursively fuzzy-searches all files and subdirectories under the current folder.",
			"Press Tab inside fzf to multi-select several files, then Enter to mark them all in Yazi!",
			"Picking a single folder jumps into it; picking a single file reveals and highlights it."),
	},
	{
		cat = "Search", key = "Z", desc = "Jump to a recent / frequent directory via zoxide",
		run = { { "plugin", { "zoxide" } } },
		doc = doc("Search", "Historical Directory Jump (zoxide)", "Z",
			"Opens an interactive fzf list of your most visited directories tracked by zoxide.",
			"Every folder you visit in Fish or Yazi automatically trains zoxide for instant jumps.",
			"Great for teleporting across Projects, Downloads, ~/.config, etc. in 2 keystrokes."),
	},
	{
		cat = "Search", key = "s", desc = "Search files by filename across subfolders (fd)",
		run = { { "search", { via = "fd" } } },
		doc = doc("Search", "Recursive Filename Search (fd)", "s",
			"Finds files by name across all subdirectories using fd and shows results as a virtual folder.",
			"You can preview, select, copy, rename, or open files directly from the search results!",
			"Press Ctrl+s or Esc to exit the virtual search view and return to your folder."),
	},
	{
		cat = "Search", key = "S", desc = "Search text inside files (ripgrep)",
		run = { { "search", { via = "rg" } } },
		doc = doc("Search", "Full-Text Content Search (ripgrep)", "S",
			"Searches inside the contents of files recursively using ripgrep (rg) and lists matching files.",
			"Supports regex patterns and automatically respects .gitignore rules.",
			"Press Ctrl+s or Esc to leave the search results view."),
	},
	{
		cat = "Search", key = "Ctrl+f", desc = "Find next matching filename in current folder",
		run = { { "find", { smart = true } } },
		doc = doc("Search", "Find Next File (jump without hiding)", "Ctrl+f",
			"Highlights matching files in the current directory without hiding non-matches (unlike Filter).",
			"Press n to jump to the next match and Shift+N to jump to the previous match.",
			"Uses smart-case regex: lowercase is case-insensitive, any UPPERCASE makes it case-sensitive."),
	},
	{
		cat = "Search", key = "?", desc = "Find previous matching filename in current folder",
		run = { { "find", { previous = true, smart = true } } },
		doc = doc("Search", "Find Previous File", "?",
			"Same as Find Next, but searches upwards from the current cursor position.",
			"Use n / Shift+N afterwards to cycle through all highlighted matches."),
	},
	{
		cat = "Search", key = "Ctrl+s", desc = "Cancel ongoing search or clear filter",
		run = { { "escape", { search = true, filter = true } } },
		doc = doc("Search", "Clear Search / Filter", "Ctrl+s",
			"Exits a virtual fd/ripgrep search view and clears any active folder filter.",
			"Restores the normal directory listing immediately."),
	},

	-- ═══ SMART & MULTI SELECTION ═══
	{
		cat = "Select", key = "Spotlight", desc = "Select all files with SAME EXTENSION as hovered",
		fn = select_same_ext,
		doc = doc("Select", "Select Same Extension", "Spotlight",
			"Instantly selects every file in the current folder sharing the hovered file's extension.",
			"Example: hover any .png, press / -> 'same ext' -> Enter to mark every .png in the folder.",
			"After selecting, press y (copy), x (cut), d (trash), or Esc to clear selection."),
	},
	{
		cat = "Select", key = "Spotlight", desc = "Select all FILES only (skip folders)",
		fn = function() select_by_kind(false) end,
		doc = doc("Select", "Select All Files Only", "Spotlight",
			"Selects every regular file in the current folder while leaving directories unselected.",
			"Super useful for moving or archiving loose files without touching subfolders."),
	},
	{
		cat = "Select", key = "Spotlight", desc = "Select all FOLDERS only (skip files)",
		fn = function() select_by_kind(true) end,
		doc = doc("Select", "Select All Folders Only", "Spotlight",
			"Selects every subdirectory in the current folder while leaving files unselected.",
			"Press Esc to clear all selections afterwards."),
	},
	{
		cat = "Select", key = "Space", desc = "Toggle selection on hovered item & move down",
		run = { { "toggle", {} }, { "arrow", { 1 } } },
		doc = doc("Select", "Toggle Single Selection", "Space",
			"Marks or unmarks the currently hovered item and automatically advances the cursor down 1 row.",
			"Best for cherry-picking: Space x3 -> Down -> Space picks 3 items, skips 1, picks 1 more.",
			"Press Space again on a marked item to unmark just that item; Esc unmarks everything."),
	},
	{
		cat = "Select", key = "Ctrl+a", desc = "Select ALL items in current folder",
		run = { { "toggle_all", { state = "on" } } },
		doc = doc("Select", "Select All", "Ctrl+a",
			"Selects every visible item in the current directory (respects active Filter!).",
			"Pair with Filter (f) to bulk-select by pattern: f -> .mp3$ -> Enter -> Ctrl+a."),
	},
	{
		cat = "Select", key = "Ctrl+r", desc = "Invert current selection",
		run = { { "toggle_all", {} } },
		doc = doc("Select", "Invert Selection", "Ctrl+r",
			"Flips selection: everything unselected becomes selected, and selected items become unselected.",
			"Fastest way to select 'everything except 2 files': mark those 2 with Space, then press Ctrl+r!"),
	},
	{
		cat = "Select", key = "v", desc = "Visual selection mode (select contiguous range)",
		run = { { "visual_mode", {} } },
		doc = doc("Select", "Visual Range Select", "v",
			"Starts block selection from the current cursor. Move up/down to highlight a contiguous range.",
			"Press v again to lock the block in, then move elsewhere to add more with Space or another v!",
			"Use Shift+V to unselect a range instead."),
	},
	{
		cat = "Select", key = "Shift+V", desc = "Visual UNSELECT mode (unmark a range)",
		run = { { "visual_mode", { unset = true } } },
		doc = doc("Select", "Visual Range Unselect", "Shift+V",
			"Highlights a contiguous block to REMOVE from your current selection.",
			"Press Shift+V or Esc when done to finish unmarking the range."),
	},
	{
		cat = "Select", key = "Esc", desc = "Clear all selections & exit visual mode",
		run = { { "escape", { all = true } } },
		doc = doc("Select", "Clear Selection / Escape", "Esc",
			"Exits visual mode, clears Space-marked selections, and clears find highlights.",
			"Note: to cancel a copy/cut (yank), use Shift+Y or Shift+X (unyank)."),
	},

	-- ═══ FILE OPERATIONS ═══
	{
		cat = "File", key = "Enter", desc = "Open selected file(s) with default app",
		run = { { "open", {} } },
		doc = doc("File", "Open File(s)", "Enter",
			"Opens the hovered or selected file(s) using your default app (imv, Decibels, Celluloid, etc.).",
			"Images open in imv-dir, audio in Decibels, video in Celluloid, text in $EDITOR.",
			"Use Shift+O (or Shift+Enter) to pick a different application interactively."),
	},
	{
		cat = "File", key = "O", desc = "Open file with... (choose application)",
		run = { { "open", { interactive = true } } },
		doc = doc("File", "Open With (Interactive)", "O",
			"Displays a picker menu of all configured openers for the selected file type.",
			"Also includes 'Show media info' for audio/video files using mediainfo."),
	},
	{
		cat = "File", key = "a", desc = "Create new file or folder (end name with / for dir)",
		run = { { "create", {} } },
		doc = doc("File", "Create File or Directory", "a",
			"Creates a new file — or a directory if the name ends with a trailing slash (/).",
			"Supports nested paths automatically! Example: 'notes/2026/todo.md' or 'assets/icons/'",
			"Use Shift+A for bulk-creating multiple files at once in your editor."),
	},
	{
		cat = "File", key = "A", desc = "Bulk create multiple files in editor",
		run = { { "bulk_create", {} } },
		doc = doc("File", "Bulk Create", "A",
			"Opens your text editor where each line you write creates a new file or folder (trailing /).",
			"Save and close the editor to create all listed paths in one shot."),
	},
	{
		cat = "File", key = "r", desc = "Rename file(s) (bulk rename when multiple selected)",
		run = { { "rename", { cursor = "before_ext" } } },
		doc = doc("File", "Rename / Bulk Rename", "r",
			"Renames the hovered file with cursor placed right before the file extension.",
			"If multiple files are selected (via Space/v/Ctrl+a), opens them all in $EDITOR for bulk rename!"),
	},
	{
		cat = "File", key = "y", desc = "Copy (yank) selected files",
		run = { { "yank", {} } },
		doc = doc("File", "Copy / Yank Files", "y",
			"Marks hovered or selected files for copying (does not duplicate until you press p to paste).",
			"Navigate to destination folder and press p (paste) or P (overwrite). Press Shift+Y to cancel."),
	},
	{
		cat = "File", key = "x", desc = "Cut (move) selected files",
		run = { { "yank", { cut = true } } },
		doc = doc("File", "Cut / Move Files", "x",
			"Marks hovered or selected files to be moved when you press p in the target directory.",
			"Safe until pasted — press Shift+X or Shift+Y to cancel the cut at any time."),
	},
	{
		cat = "File", key = "p", desc = "Paste copied or cut files here",
		run = { { "paste", {} } },
		doc = doc("File", "Paste Files", "p",
			"Copies or moves yanked files into the current directory (runs asynchronously in background).",
			"Never overwrites existing files with the same name — auto-renames conflicts safely.",
			"Press w to watch progress on large file transfers, or use Shift+P to force overwrite."),
	},
	{
		cat = "File", key = "P", desc = "Paste and OVERWRITE existing files",
		run = { { "paste", { force = true } } },
		doc = doc("File", "Force Paste (Overwrite)", "P",
			"Pastes yanked files and replaces any existing files with matching names.",
			RED .. "CAUTION: " .. RST .. WHT .. "Overwrites destination files without auto-renaming."),
	},
	{
		cat = "File", key = "Y / X", desc = "Cancel copy / cut (unyank)",
		run = { { "unyank", {} } },
		doc = doc("File", "Cancel Copy / Cut (Unyank)", "Shift+Y",
			"Clears the active copy (yank) or cut buffer so files are no longer highlighted for paste.",
			"Both Shift+Y and Shift+X do the exact same thing."),
	},
	{
		cat = "File", key = "-", desc = "Create symlink to yanked files (absolute path)",
		run = { { "link", {} } },
		doc = doc("File", "Symlink (Absolute Path)", "-",
			"First yank (y) the target file(s), navigate to destination, then press - to create symlinks.",
			"Creates symbolic links pointing to the full /home/... absolute path."),
	},
	{
		cat = "File", key = "_", desc = "Create symlink to yanked files (relative path)",
		run = { { "link", { relative = true } } },
		doc = doc("File", "Symlink (Relative Path)", "_",
			"First yank (y) the target file(s), then press _ in destination to create relative symlinks.",
			"Preferred inside git repos or portable project folders."),
	},
	{
		cat = "File", key = "Ctrl+-", desc = "Create hardlink to yanked files",
		run = { { "hardlink", {} } },
		doc = doc("File", "Hardlink Files", "Ctrl+-",
			"Creates hardlinks to yanked files (same filesystem only; shares inode without duplicating data).",
			"First mark source files with y, then press Ctrl+- in the destination directory."),
	},
	{
		cat = "File", key = "d", desc = "Move selected files to Trash (recoverable)",
		run = { { "remove", {} } },
		doc = doc("File", "Move to Trash", "d",
			"Prompts for confirmation, then moves hovered or selected items to the system Trash bin.",
			"Recoverable! Press g then t (or search 'Trash' in Spotlight) to inspect/restore trashed files."),
	},
	{
		cat = "File", key = "D", desc = "PERMANENTLY delete selected files (bypass Trash)",
		run = { { "remove", { permanently = true } } },
		doc = doc("File", "Permanent Delete", "Shift+D",
			"Prompts for confirmation, then permanently erases hovered or selected files from disk.",
			RED .. "WARNING: " .. RST .. WHT .. "Cannot be undone! Use lowercase d if you want Trash instead."),
	},
	{
		cat = "File", key = "Tab", desc = "Spot / inspect detailed file metadata & preview info",
		run = { { "spot", {} } },
		doc = doc("File", "Spot File Metadata", "Tab",
			"Opens a floating detail table showing MIME type, size, permissions, image dimensions, codecs, etc.",
			"Uses exiftool / mediainfo / file under the hood. Press Tab or Esc to close."),
	},

	-- ═══ COPY TO CLIPBOARD ═══
	{
		cat = "Copy", key = "c c", desc = "Copy full file path to clipboard",
		run = { { "copy", { "path" } } },
		doc = doc("Copy", "Copy Full Path", "c c",
			"Copies the absolute path (e.g. /home/user/Downloads/file.png) to your Wayland clipboard.",
			"Works with multiple selected files (one path per line)."),
	},
	{
		cat = "Copy", key = "c d", desc = "Copy parent directory path to clipboard",
		run = { { "copy", { "dirpath" } } },
		doc = doc("Copy", "Copy Directory Path", "c d",
			"Copies the path of the folder containing the hovered file (without the filename).",
			"Handy when you want to paste a folder path into a terminal or file dialog."),
	},
	{
		cat = "Copy", key = "c f", desc = "Copy filename to clipboard",
		run = { { "copy", { "filename" } } },
		doc = doc("Copy", "Copy Filename", "c f",
			"Copies just the filename with extension (e.g. report.pdf) to your clipboard."),
	},
	{
		cat = "Copy", key = "c n", desc = "Copy filename WITHOUT extension",
		run = { { "copy", { "name_without_ext" } } },
		doc = doc("Copy", "Copy Stem (No Extension)", "c n",
			"Copies just the base filename without its extension (e.g. report.pdf -> report)."),
	},
	{
		cat = "Copy", key = "c C", desc = "Copy file:// URL to clipboard",
		run = { { "copy", { "url" } } },
		doc = doc("Copy", "Copy File URL", "c C",
			"Copies the file path formatted as a URI (file:///home/user/...) to the clipboard."),
	},

	-- ═══ VIEW & LINEMODE ═══
	{
		cat = "View", key = ".", desc = "Toggle hidden dotfiles visibility",
		run = { { "hidden", { "toggle" } } },
		doc = doc("View", "Toggle Hidden Files", ".",
			"Shows or hides files and folders starting with a dot (like .config, .bashrc, .git).",
			"Takes effect immediately across all tabs."),
	},
	{
		cat = "View", key = "m s", desc = "Show file SIZE next to names (linemode)",
		run = { { "linemode", { "size" } } },
		doc = doc("View", "Linemode: Size", "m s",
			"Displays human-readable file sizes (KB/MB/GB) aligned on the right side of every row.",
			"Switch back to minimal view anytime with m n (linemode none)."),
	},
	{
		cat = "View", key = "m m", desc = "Show MODIFIED TIME next to names (linemode)",
		run = { { "linemode", { "mtime" } } },
		doc = doc("View", "Linemode: Modified Time", "m m",
			"Displays each file's last-modified date/time on the right side of the file list."),
	},
	{
		cat = "View", key = "m p", desc = "Show PERMISSIONS next to names (linemode)",
		run = { { "linemode", { "permissions" } } },
		doc = doc("View", "Linemode: Permissions", "m p",
			"Displays Unix permission bits (e.g. -rwxr-xr-x) on the right side of each row."),
	},
	{
		cat = "View", key = "m b", desc = "Show CREATION / BIRTH TIME (linemode)",
		run = { { "linemode", { "btime" } } },
		doc = doc("View", "Linemode: Birth Time", "m b",
			"Displays each file's creation timestamp (supported on btrfs/ext4) on the right."),
	},
	{
		cat = "View", key = "m o", desc = "Show OWNER / GROUP next to names (linemode)",
		run = { { "linemode", { "owner" } } },
		doc = doc("View", "Linemode: Owner", "m o",
			"Displays user:group ownership on the right side of every entry."),
	},
	{
		cat = "View", key = "m n", desc = "Hide extra column info (linemode none)",
		run = { { "linemode", { "none" } } },
		doc = doc("View", "Linemode: None", "m n",
			"Clears the right-side metadata column for the cleanest filename display."),
	},

	-- ═══ SORTING ═══
	{
		cat = "Sort", key = ",", desc = "Open interactive Sort Picker (Endfield modal)",
		run = { { "plugin", { "sort-menu" } } },
		doc = doc("Sort", "Interactive Sort Picker", ",",
			"Opens the Endfield sort menu to switch sort mode, flip ascending/descending (r), or toggle folders-first (d).",
			"Pressing the currently active sort key again flips its direction live — just like clicking a column header."),
	},
	{
		cat = "Sort", key = ", m", desc = "Sort by modified time — NEWEST first (default)",
		run = { { "sort", { "mtime", reverse = true } } },
		doc = doc("Sort", "Newest First (Modified Time)", ", m",
			"Sorts files so the most recently modified items appear at the top (your default sort).",
			"Ideal for ~/Downloads or finding files you just edited or exported."),
	},
	{
		cat = "Sort", key = ", m r", desc = "Sort by modified time — OLDEST first",
		run = { { "sort", { "mtime", reverse = false } } },
		doc = doc("Sort", "Oldest First (Modified Time)", ", m r",
			"Sorts files from oldest modified to newest modified."),
	},
	{
		cat = "Sort", key = ", s", desc = "Sort by size — LARGEST first",
		run = { { "sort", { "size", reverse = true } } },
		doc = doc("Sort", "Largest First (Size)", ", s",
			"Sorts files from biggest to smallest.",
			"Great for hunting down large videos, archives, or disk hogs."),
	},
	{
		cat = "Sort", key = ", s r", desc = "Sort by size — SMALLEST first",
		run = { { "sort", { "size", reverse = false } } },
		doc = doc("Sort", "Smallest First (Size)", ", s r",
			"Sorts files from smallest to largest."),
	},
	{
		cat = "Sort", key = ", a", desc = "Sort alphabetically (A -> Z)",
		run = { { "sort", { "alphabetical", reverse = false } } },
		doc = doc("Sort", "Alphabetical (A -> Z)", ", a",
			"Standard A-to-Z alphabetical sort (default Yazi order, directories first)."),
	},
	{
		cat = "Sort", key = ", A", desc = "Sort alphabetically (Z -> A)",
		run = { { "sort", { "alphabetical", reverse = true } } },
		doc = doc("Sort", "Alphabetical Reverse (Z -> A)", ", A",
			"Reverse alphabetical sort from Z down to A."),
	},
	{
		cat = "Sort", key = ", n", desc = "Sort naturally (file1, file2, file10)",
		run = { { "sort", { "natural", reverse = false } } },
		doc = doc("Sort", "Natural Number Sort", ", n",
			"Sorts embedded numbers in human order (ep2 before ep10 instead of ep10 before ep2).",
			"Best for numbered screenshots, episodes, chapters, or pages."),
	},
	{
		cat = "Sort", key = ", N", desc = "Sort naturally (reverse)",
		run = { { "sort", { "natural", reverse = true } } },
		doc = doc("Sort", "Natural Sort (Reverse)", ", N",
			"Reverse human-number order (highest numbers first)."),
	},
	{
		cat = "Sort", key = ", e", desc = "Sort by file extension",
		run = { { "sort", { "extension", reverse = false } } },
		doc = doc("Sort", "Sort by Extension", ", e",
			"Groups files cleanly by their extension (.jpg, .mp3, .pdf, .png, etc.).",
			"Makes visual-selecting all files of one type super easy."),
	},
	{
		cat = "Sort", key = ", b", desc = "Sort by creation / birth time",
		run = { { "sort", { "btime", reverse = false } }, { "linemode", { "btime" } } },
		doc = doc("Sort", "Sort by Creation Time", ", b",
			"Sorts files by filesystem creation (birth) time and shows creation timestamps."),
	},
	{
		cat = "Sort", key = ", r", desc = "Sort randomly (shuffle)",
		run = { { "sort", { "random", reverse = false } } },
		doc = doc("Sort", "Random Shuffle Sort", ", r",
			"Randomizes the file list order — fun for browsing wallpaper or music folders."),
	},

	-- ═══ GO / NAVIGATE ═══
	{
		cat = "Go", key = "g h", desc = "Go to Home directory (~)",
		run = { { "cd", { HOME } } },
		doc = doc("Go", "Home Directory", "g h",
			"Jumps straight to your home directory (" .. HOME .. ")."),
	},
	{
		cat = "Go", key = "g d", desc = "Go to Downloads (~/Downloads)",
		run = { { "cd", { HOME .. "/Downloads" } } },
		doc = doc("Go", "Downloads Folder", "g d",
			"Jumps directly to ~/Downloads."),
	},
	{
		cat = "Go", key = "g c", desc = "Go to Config (~/.config)",
		run = { { "cd", { HOME .. "/.config" } } },
		doc = doc("Go", "Config Directory", "g c",
			"Jumps directly to ~/.config (sway, waybar, kitty, yazi, imv, fastfetch, etc.)."),
	},
	{
		cat = "Go", key = "g t", desc = "Go to system Trash bin",
		run = { { "plugin", { "trash" } } },
		doc = doc("Go", "Open Trash Bin", "g t",
			"Opens your freedesktop Trash directory so you can inspect or recover files deleted with d."),
	},
	{
		cat = "Go", key = "g Space", desc = "Go to any path interactively (cd)",
		run = { { "cd", { interactive = true } } },
		doc = doc("Go", "Interactive Path Jump (cd)", "g Space",
			"Opens a path prompt with Tab autocompletion so you can type any directory path (e.g. /etc/ or ~/Projects)."),
	},
	{
		cat = "Go", key = "g f", desc = "Follow hovered symlink to its real target",
		run = { { "follow", {} } },
		doc = doc("Go", "Follow Symlink", "g f",
			"Jumps directly to the real destination file or folder pointed to by a symbolic link."),
	},
	{
		cat = "Go", key = "H", desc = "Go BACK to previous directory in history",
		run = { { "back", {} } },
		doc = doc("Go", "History Back", "Shift+H",
			"Steps backward through your visited folder history (like browser Back button).",
			"Use Shift+L to step forward again."),
	},
	{
		cat = "Go", key = "L", desc = "Go FORWARD to next directory in history",
		run = { { "forward", {} } },
		doc = doc("Go", "History Forward", "Shift+L",
			"Steps forward through your folder history after going back with Shift+H."),
	},
	{
		cat = "Go", key = "g g", desc = "Jump to top of directory list",
		run = { { "arrow", { "top" } } },
		doc = doc("Go", "Jump to Top", "g g",
			"Moves the cursor straight to the very first item in the current directory."),
	},
	{
		cat = "Go", key = "G", desc = "Jump to bottom of directory list",
		run = { { "arrow", { "bot" } } },
		doc = doc("Go", "Jump to Bottom", "Shift+G",
			"Moves the cursor straight to the very last item in the current directory."),
	},

	-- ═══ TABS ═══
	{
		cat = "Tab", key = "t t", desc = "Create a new tab in current directory",
		run = { { "tab_create", { current = true } } },
		doc = doc("Tab", "New Tab", "t t",
			"Opens a new Yazi tab starting in the current folder so you can work in two places at once.",
			"Switch tabs with 1-9 or [ / ]. Close the current tab with Ctrl+c."),
	},
	{
		cat = "Tab", key = "t r", desc = "Rename current tab",
		run = { { "tab_rename", { interactive = true } } },
		doc = doc("Tab", "Rename Tab", "t r",
			"Sets a custom label on the active tab in the top tab bar."),
	},
	{
		cat = "Tab", key = "Ctrl+c", desc = "Close current tab (or quit if last tab)",
		run = { { "close", {} } },
		doc = doc("Tab", "Close Tab", "Ctrl+c",
			"Closes the active tab cleanly. If only one tab is open, exits Yazi."),
	},
	{
		cat = "Tab", key = "]", desc = "Switch to next tab",
		run = { { "tab_switch", { 1, relative = true } } },
		doc = doc("Tab", "Next Tab", "]",
			"Cycles to the next tab to the right (wraps around). You can also press 1-9 directly."),
	},
	{
		cat = "Tab", key = "[", desc = "Switch to previous tab",
		run = { { "tab_switch", { -1, relative = true } } },
		doc = doc("Tab", "Previous Tab", "[",
			"Cycles to the previous tab to the left (wraps around)."),
	},

	-- ═══ SHELL & APP ═══
	{
		cat = "Shell", key = ";", desc = "Run shell command in background",
		run = { { "shell", { interactive = true } } },
		doc = doc("Shell", "Run Shell Command (Background)", ";",
			"Prompts for a shell command run in the current folder without pausing Yazi.",
			"Use %s or \"$0\" for hovered/selected files (e.g. '7z x %s' or 'chmod +x %s').",
			"Use : instead if you want to read the command's terminal output before returning."),
	},
	{
		cat = "Shell", key = ":", desc = "Run shell command (block & show output)",
		run = { { "shell", { block = true, interactive = true } } },
		doc = doc("Shell", "Run Shell Command (Interactive / Blocking)", ":",
			"Temporarily hides Yazi, runs your shell command in the terminal, and returns when it finishes.",
			"Great for interactive tools (e.g. 'git status; read', 'nvim %s', 'fish' to drop into a subshell!)."),
	},
	{
		cat = "App", key = "M", desc = "Mount / unmount drives & USB partitions",
		run = { { "plugin", { "mount" } } },
		doc = doc("App", "Drive & USB Mount Manager", "Shift+M",
			"Opens an interactive list of all disks, partitions, and USB drives.",
			"Keys inside Mount:  m (mount)  |  u (unmount)  |  e (eject)  |  l / → (open mountpoint)  |  q (quit)."),
	},
	{
		cat = "File", key = "Spotlight", desc = "Compress hovered / selected files to archive (7z)",
		run = { { "shell", { "printf 'Archive name (e.g. out.zip or out.7z): '; read -r name; [ -n \"$name\" ] && 7z a \"$name\" \"$@\"", block = true } } },
		doc = doc("File", "Compress to .zip / .7z / .tar", "Spotlight",
			"Packs all selected (or hovered) files & folders into a compressed archive using 7z.",
			"Type e.g. 'backup.zip' or 'assets.7z' and hit Enter. (Yazi already extracts archives on Enter!)"),
	},
	{
		cat = "App", key = "w", desc = "Open Task Manager (background copies / deletes)",
		run = { { "tasks:show", {} } },
		doc = doc("App", "Task Manager", "w",
			"Shows all running background jobs (large copies, moves, deletes, preloads) with live progress.",
			"You can inspect errors or cancel stuck background tasks from inside this panel."),
	},
	{
		cat = "App", key = "~ / F1", desc = "Open Yazi built-in full keymap help",
		run = { { "help", {} } },
		doc = doc("App", "Built-in Keymap Help", "~ / F1",
			"Opens Yazi's native searchable keybinding reference for every mode (mgr, tasks, input, etc.)."),
	},
	{
		cat = "App", key = "q", desc = "Quit Yazi (cd shell to current folder when using y)",
		run = { { "quit", {} } },
		doc = doc("App", "Quit Yazi", "q",
			"Exits Yazi cleanly. If launched with 'y', your fish shell automatically cd's into the last folder.",
			"Use Shift+Q if you want to quit without changing your shell's working directory."),
	},
	{
		cat = "App", key = "Q", desc = "Quit Yazi WITHOUT changing shell directory",
		run = { { "quit", { no_cwd_file = true } } },
		doc = doc("App", "Quit (Keep Original Directory)", "Shift+Q",
			"Exits Yazi without writing the cwd-file, so launching via 'y' leaves your terminal in its original folder."),
	},
}

local M = {}

function M:entry()
	local c = P.reload()
	local permit = ui.hide()

	local child, err = Command("fzf")
		:arg("--ansi")
		:arg("--no-multi")
		:arg("--layout=reverse")
		:arg("--border=rounded")
		:arg("--border-label= YAZI SPOTLIGHT ")
		:arg("--border-label-pos=3")
		:arg("--margin=4%,6%")
		:arg("--padding=1,2")
		:arg("--prompt=❯ ")
		:arg("--pointer=▶")
		:arg("--header=Type to search all commands • ↑/↓ preview docs below • Enter run • Esc cancel")
		:arg("--delimiter=\t")
		:arg("--with-nth=2")
		:arg("--preview=printf '%b\\n' {3}")
		:arg("--preview-window=down:7:wrap:border-top")
		:arg("--preview-label= DOCS & TIPS ")
		:arg("--preview-label-pos=3")
		:arg("--color=" .. P.fzf_colors(c))
		:stdin(Command.PIPED)
		:stdout(Command.PIPED)
		:spawn()

	if not child then
		permit:drop()
		return ya.notify { title = "Spotlight", content = "Failed to launch fzf: " .. tostring(err), timeout = 5, level = "error" }
	end

	local cat_ansi = P.ansi_fg(c.accent, false)
	local dim_ansi = P.ansi_fg(c.text_dim, false)
	local lines = {}
	for i, item in ipairs(COMMANDS) do
		lines[i] = string.format(
			"%d\t%s[%-6s]\27[0m  %-50s  %s[%s]\27[0m\t%s\n",
			i,
			cat_ansi,
			item.cat,
			item.desc,
			dim_ansi,
			item.key,
			item.doc
		)
	end

	child:write_all(table.concat(lines))
	child:flush()

	local output, wait_err = child:wait_with_output()
	permit:drop()

	if not output then
		return ya.notify { title = "Spotlight", content = "Failed to read fzf output: " .. tostring(wait_err), timeout = 5, level = "error" }
	end

	if not output.status.success then
		return
	end

	local idx = tonumber(output.stdout:match("^(%d+)\t"))
	local chosen = idx and COMMANDS[idx]
	if not chosen then
		return
	end

	if chosen.fn then
		chosen.fn()
	elseif chosen.run then
		for _, step in ipairs(chosen.run) do
			ya.emit(step[1], step[2])
		end
	end
end

return M
