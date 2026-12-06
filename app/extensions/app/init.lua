-- luacast's own commands: its settings, config file and folders, backups, updates, quitting.
local repo = "https://github.com/raeperd/luacast"
local dir = luacast.dir
-- Only opening the config file needs the file itself: where the app looks for it, as `config::path()` has it.
local config_file = dir .. "/config.json"

local function open_config()
  local file = assert(io.open(config_file, "a"))
  if file:seek("end") == 0 then
    file:write("{}\n")
  end
  file:close()
  luacast.open(config_file, "edit")
end

-- `backup_dir` in the config, so a test can keep backups off the real Desktop.
local function backup_dir()
  return luacast.config.backup_dir or os.getenv("HOME") .. "/Desktop"
end

local commands = {
  { title = "Open Config File", run = open_config },
  { title = "Open Extensions Folder", run = function() luacast.open(dir .. "/extensions") end },
  { title = "Open Data Folder", run = function() luacast.open(dir) end },
  { title = "Export Backup", run = function()
    local out = backup_dir() .. "/luacast-backup-" .. os.date("%Y-%m-%d-%H%M") .. ".zip"
    -- Clipboard history is history, not setup: its file and its folder stay out. -y keeps symbolic
    -- links as links.
    local args = { "-c", 'cd "$1" && shift && exec /usr/bin/zip -qry "$@"', "sh", dir, out, ".", "-x" }
    for _, name in ipairs({ "clipboard.json", "clipboard" }) do
      args[#args + 1] = name
      args[#args + 1] = name .. "/*"
    end
    local _, status, err = luacast.exec("/bin/sh", args)
    assert(status == 0, err)
    luacast.open(out, "reveal")
  end },
  { title = "Import Backup", run = function()
    local folder, newest = backup_dir(), nil
    for _, name in ipairs(luacast.fs.list(folder)) do
      if name:match("^luacast%-backup%-.*%.zip$") and (not newest or name > newest) then
        newest = name
      end
    end
    assert(newest, "no luacast-backup-*.zip in " .. folder)
    if luacast.confirm("Restore " .. newest .. " over " .. dir .. "?") then
      local _, status, err = luacast.exec("/usr/bin/unzip", { "-oq", folder .. "/" .. newest, "-d", dir })
      assert(status == 0, err)
    end
  end },
  { title = "Check for Updates", run = function()
    -- Offline, or no release yet: the releases page.
    local ok, body, status = pcall(luacast.http.get, "https://api.github.com/repos/raeperd/luacast/releases/latest")
    local decoded, release = pcall(luacast.json.decode, ok and status == 200 and body or "")
    luacast.open(decoded and release.html_url or repo .. "/releases")
  end },
  -- The settings with no row of their own below are edited in the file.
  { title = "luacast Settings", run = open_config },
  { title = "About luacast", run = function() luacast.open(repo) end },
  { title = "Quit luacast", run = function() luacast.open("luacast://quit") end },
}

-- A row for each value of the settings with a few to pick from, such as `Theme: Light` and
-- `Drag to Move: On`: { title, config field, values }, the default first.
for _, setting in ipairs({
  { "Theme", "theme", { "dark", "light", "system" } },
  { "Interface Size", "size", { "default", "large", "larger" } },
  { "Window Mode", "window_mode", { "expanded", "compact" } },
  { "Drag to Move", "drag_to_move", { false, true } },
  { "Launch at Login", "launch_at_login", { false, true } },
}) do
  local title, field, values = table.unpack(setting)
  for _, value in ipairs(values) do
    local name = value == true and "On" or value == false and "Off" or value:gsub("^%l", string.upper)
    commands[#commands + 1] = {
      title = title .. ": " .. name,
      run = function() luacast.config[field] = value end,
      current = function()
        local now = luacast.config[field]
        if now == nil then
          now = values[1]
        end
        return now == value
      end,
    }
  end
end

return {
  -- ⌘, in the launcher.
  settings = open_config,
  search = function(q)
    -- Counts characters, not the bytes of a multi-byte one.
    if select(2, q:gsub("[^\128-\191]", "")) < 2 then
      return {}
    end
    local rows = {}
    for _, command in ipairs(commands) do
      local score = luacast.match(q, command.title)
      if score then
        local subtitle = command.current and command.current() and "luacast, current" or "luacast"
        rows[#rows + 1] = { title = command.title, subtitle = subtitle, run = command.run, score = score }
      end
    end
    return rows
  end,
}
