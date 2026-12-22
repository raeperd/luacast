-- luacast's own commands: settings, config/folders, backups, updates, quitting.
local repo, dir = "https://github.com/raeperd/luacast", luacast.dir
local config_file = dir .. "/config.json"

local function open_config()
  local file = assert(io.open(config_file, "a"))
  if file:seek("end") == 0 then file:write("{}\n") end
  file:close()
  luacast.open(config_file, "edit")
end

-- `backup_dir` in the config keeps tests off the real Desktop.
local function backup_dir() return luacast.config.backup_dir or luacast.fs.expand("~/Desktop") end

local commands = {
  { title = "Open Config File", run = open_config },
  { title = "Open Extensions Folder", run = function() luacast.open(dir .. "/extensions") end },
  { title = "Open Data Folder", run = function() luacast.open(dir) end },
  { title = "Export Backup", run = function()
    local out = backup_dir() .. "/luacast-backup-" .. os.date("%Y-%m-%d-%H%M") .. ".zip"
    -- Clipboard history stays out; -y keeps symlinks as links.
    local _, status, err = luacast.exec("/usr/bin/zip", {
      "-qry", out, ".", "-x", "clipboard.json", "clipboard", "clipboard/*",
    }, { cwd = dir })
    assert(status == 0, err)
    luacast.open(out, "reveal")
  end },
  { title = "Import Backup", run = function()
    local folder, newest = backup_dir(), nil
    for _, name in ipairs(luacast.fs.list(folder)) do
      if name:match("^luacast%-backup%-.*%.zip$") and (not newest or name > newest) then newest = name end
    end
    assert(newest, "no luacast-backup-*.zip in " .. folder)
    if luacast.confirm("Restore " .. newest .. " over " .. dir .. "?") then
      local _, status, err = luacast.exec("/usr/bin/unzip", { "-oq", folder .. "/" .. newest, "-d", dir })
      assert(status == 0, err)
    end
  end },
  { title = "Check for Updates", run = function()
    local ok, body, status = pcall(luacast.http.get, "https://api.github.com/repos/raeperd/luacast/releases/latest")
    local decoded, release = pcall(luacast.json.decode, ok and status == 200 and body or "")
    luacast.open(decoded and release.html_url or repo .. "/releases")
  end },
  { title = "luacast Settings", run = open_config },
  { title = "Set luacast Shortcut…", run = function() luacast.open("luacast://set-shortcut") end, keep_open = true },
  { title = "About luacast", run = function() luacast.open(repo) end },
  { title = "Quit luacast", run = function() luacast.open("luacast://quit") end },
}

for _, setting in ipairs({
  { "Theme", "theme", { "dark", "light", "system" } },
  { "Interface Size", "size", { "default", "large", "larger" } },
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
        if now == nil then now = values[1] end
        return now == value
      end,
    }
  end
end

return {
  settings = open_config,
  search = function(q)
    if (utf8.len(q) or 0) < 2 then return {} end
    local rows = {}
    for _, cmd in ipairs(commands) do
      local score = luacast.match(q, cmd.title)
      if score then
        rows[#rows + 1] = {
          title = cmd.title,
          subtitle = cmd.current and cmd.current() and "luacast, current" or "luacast",
          primary = cmd.current and "Apply Setting" or "Run Command",
          run = cmd.run,
          keep_open = cmd.keep_open,
          score = score,
        }
      end
    end
    return rows
  end,
}
