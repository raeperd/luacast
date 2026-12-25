-- luacast's own commands: settings, config/folders, backups, quitting.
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
  { title = "Open Config File", names = { "설정 파일 열기" }, run = open_config },
  { title = "Open Extensions Folder", names = { "확장 프로그램 폴더 열기" },
    run = function() luacast.open(dir .. "/extensions") end },
  { title = "Open Data Folder", names = { "데이터 폴더 열기" }, run = function() luacast.open(dir) end },
  { title = "Export Backup", names = { "백업 내보내기" }, run = function()
    local out = backup_dir() .. "/luacast-backup-" .. os.date("%Y-%m-%d-%H%M") .. ".zip"
    -- Clipboard history stays out; -y keeps symlinks as links.
    local _, status, err = luacast.exec("/usr/bin/zip", {
      "-qry", out, ".", "-x", "clipboard.json*", "clipboard", "clipboard/*",
    }, { cwd = dir })
    assert(status == 0, err)
    luacast.open(out, "reveal")
  end },
  { title = "Import Backup", names = { "백업 가져오기" }, run = function()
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
  { title = "Set luacast Shortcut…", names = { "단축키 설정" }, keep_open = true,
    run = function() luacast.open("luacast://set-shortcut") end },
  { title = "About luacast", names = { "luacast 정보" }, run = function() luacast.open(repo) end },
  { title = "Quit luacast", names = { "luacast 종료" }, run = function() luacast.open("luacast://quit") end },
}

-- Title, config key, values from the default on, what it does, and its Korean name.
local settings = {
  { "Launch at Login", "launch_at_login", { false, true }, "Starts luacast when you log in", "로그인 시 열기" },
  { "Theme", "theme", { "dark", "light", "system" }, "The launcher's colours", "테마" },
  { "Interface Size", "size", { "default", "large", "larger" }, "How large the launcher is", "인터페이스 크기" },
  { "Drag to Move", "drag_to_move", { false, true }, "Drag the launcher by its search field", "드래그하여 이동" },
}
-- Left out of the root search, where they would come up beside Clipboard History itself.
local view_only = {
  { "Record Clipboard", "clipboard_history", { true, false }, "Keeps what you copy for Clipboard History", "클립보드 기록" },
  { "Learn from Picks", "learn_picks", { true, false }, "Ranks the rows you run higher", "선택 학습" },
}

local function value_name(value)
  return value == true and "On" or value == false and "Off" or (value:gsub("^%l", string.upper))
end

local function current(setting)
  local now = luacast.config[setting[2]]
  if now == nil then now = setting[3][1] end
  return now
end

for _, setting in ipairs(settings) do
  for _, value in ipairs(setting[3]) do
    commands[#commands + 1] = {
      title = setting[1] .. ": " .. value_name(value),
      names = { setting[5] },
      run = function() luacast.config[setting[2]] = value end,
      current = function() return current(setting) == value end,
    }
  end
end

local function shortcut_row(title, keys, url, icon)
  return {
    icon = icon,
    section = "Shortcuts",
    title = title,
    subtitle = keys and "Opens it from any app" or "No shortcut",
    shortcut = keys,
    primary = keys and "Change Shortcut" or "Set Shortcut",
    run = function() luacast.open(url) end,
  }
end

local function setting_row(setting)
  local title, field, values, about, korean = table.unpack(setting)
  local now, following = current(setting), values[1]
  for at, value in ipairs(values) do
    if value == now then following = values[at % #values + 1] end
  end
  return {
    section = "General",
    title = title,
    names = { korean },
    subtitle = value_name(now) .. " · " .. about,
    primary = type(now) == "boolean" and "Turn " .. value_name(following) or "Switch to " .. value_name(following),
    run = function()
      luacast.config[field] = following
      luacast.ui.refresh()
    end,
  }
end

local function settings_rows(q)
  local rows = { shortcut_row("luacast", luacast.config.hotkey, "luacast://set-shortcut") }
  local opened_by = {}
  for keys, action in pairs(luacast.config.hotkeys or {}) do
    if type(action) == "table" and action.open then opened_by[action.open] = keys end
  end
  for _, ext in ipairs(luacast.extensions()) do
    if ext.view and ext.view ~= "luacast Settings" then
      local icon = ext.path:gsub("/init%.lua$", "") .. "/icon.svg"
      local url = "luacast://set-shortcut?open=" .. luacast.url.encode(ext.name)
      rows[#rows + 1] = shortcut_row(ext.view, opened_by[ext.name], url, icon)
    end
  end
  for _, list in ipairs({ settings, view_only }) do
    for _, setting in ipairs(list) do rows[#rows + 1] = setting_row(setting) end
  end
  rows[#rows + 1] = {
    section = "General", title = "Open Config File", names = { "설정 파일 열기" },
    subtitle = "Every setting, in config.json", primary = "Open", run = open_config, keep_open = false,
  }
  local found = {}
  for _, row in ipairs(rows) do
    if q == "" or luacast.match_names(q, row.title, row.names) then
      row.learn, row.keep_open = false, row.keep_open == nil
      found[#found + 1] = row
    end
  end
  return found
end

return {
  view = { title = "luacast Settings", names = { "luacast 설정" }, placeholder = "Search settings…" },
  search = function(q, ctx)
    if ctx.view then return settings_rows(q) end
    if (utf8.len(q) or 0) < 2 then return {} end
    local rows = {}
    for _, cmd in ipairs(commands) do
      local score = luacast.match_names(q, cmd.title, cmd.names)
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
