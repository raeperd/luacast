-- Uninstall an app: `uninstall <text>` lists matching apps with Library leftovers; Enter confirms and trashes both.
local FOLDERS = {
  "Application Support", "Caches", "Preferences", "Logs", "Saved Application State", "HTTPStorages",
  "WebKit", "Containers", "Group Containers", "Application Scripts", "Cookies",
}
-- Display names only claim folders in NAME_FOLDERS, and never standard macOS Library folder names.
local NAME_FOLDERS = { ["Application Support"] = true, Caches = true, Logs = true }
local STANDARD = {}
for _, list in ipairs({
  FOLDERS,
  { "Library", "Fonts", "Frameworks", "Keychains", "Mail", "Messages", "Safari", "LaunchAgents", "Developer",
    "Calendars", "Mobile Documents", "Sounds", "Spelling", "Services", "Shortcuts", "Metadata", "Daemon Containers" },
}) do
  for _, name in ipairs(list) do STANDARD[name:lower()] = true end
end
local TEAM, ids = "^" .. string.rep("[%u%d]", 10) .. "%.", {}

local function installed()
  local dirs, apps = { "/Applications", luacast.fs.expand("~/Applications") }, {}
  for _, dir in ipairs(luacast.config.app_dirs or {}) do dirs[#dirs + 1] = luacast.fs.expand(dir) end
  for _, dir in ipairs(dirs) do
    for _, entry in ipairs(luacast.fs.list(dir)) do
      local name = entry:match("^(.+)%.app$")
      if name then
        local path = dir .. "/" .. entry
        if ids[path] == nil then
          local id = (luacast.plist.read(path .. "/Contents/Info.plist") or {}).CFBundleIdentifier
          ids[path] = type(id) == "string" and id or false
        end
        if ids[path] then apps[#apps + 1] = { name = name, path = path, id = ids[path] } end
      end
    end
  end
  return apps
end

local function within(id, entry)
  local after = entry:sub(#id + 1, #id + 1)
  return entry:sub(1, #id) == id and (after == "" or after == "." or after == "-")
end

local function claims(app, apps, folder, entry)
  local key = folder == "Group Containers" and entry:gsub(TEAM, ""):gsub("^group%.", "") or entry
  if within(app.id, key) then
    for _, other in ipairs(apps) do
      if #other.id > #app.id and within(other.id, key) then return false end
    end
    return true
  end
  local name = app.name:lower()
  if not NAME_FOLDERS[folder] or utf8.len(name) < 3 or STANDARD[name] or entry:lower() ~= name then return false end
  for _, other in ipairs(apps) do
    if other.id ~= app.id and other.name:lower() == name then return false end
  end
  return true
end

local function row(app, apps, library)
  local found = {}
  for _, folder in ipairs(FOLDERS) do
    for _, entry in ipairs(luacast.fs.list(library .. "/" .. folder)) do
      if claims(app, apps, folder, entry) then found[#found + 1] = library .. "/" .. folder .. "/" .. entry end
    end
  end
  local items = string.format("%d leftover item%s", #found, #found == 1 and "" or "s")
  return {
    title = "Uninstall " .. app.name,
    subtitle = items,
    run = function()
      local prompt = string.format("Move %s and %s to the Trash?\n\n%s\n%s", app.name, items, table.concat(found, "\n"), app.path)
      if not luacast.confirm(prompt) then return end
      local function running() return luacast.exec("/usr/bin/lsappinfo", { "find", "bundleid=" .. app.id }):find("ASN:") ~= nil end
      if running() then
        luacast.exec("/usr/bin/osascript",
          { "-e", "on run argv", "-e", "tell application id (item 1 of argv) to quit", "-e", "end run", app.id })
        for _ = 1, 50 do if not running() then break end luacast.sleep(100) end
        if running() then error(app.name .. " did not quit") end
      end
      -- Trash the app last so a partial failure still lets the user retry.
      for _, paths in ipairs({ found, { app.path } }) do
        if #paths > 0 then
          local _, status, err = luacast.exec("/usr/bin/trash", paths)
          if status ~= 0 then error("trash failed: " .. err) end
        end
      end
    end,
  }
end

return {
  keyword = "uninstall",
  keyword_only = true,
  search = function(q)
    if q == "" then return {} end
    local library, apps, found, rows = luacast.fs.expand(luacast.config.library_dir or "~/Library"), installed(), {}, {}
    for _, app in ipairs(apps) do
      local score = luacast.match(q, app.name)
      if score then found[#found + 1] = { app = app, score = score } end
    end
    for _, match in ipairs(luacast.best(found, #found)) do
      if #rows == 8 then break end
      if not luacast.fs.stat(match.app.path).real:find("^/System/") then
        rows[#rows + 1] = row(match.app, apps, library)
        rows[#rows].score = match.score
      end
    end
    return rows
  end,
}
