-- Uninstall an app: `uninstall <text>` lists matching apps with the files they left in the Library.
-- Enter asks first, then moves the leftovers and the app to the Trash.
local home = os.getenv("HOME")

-- Leftovers are looked for only one level deep in these Library folders.
local FOLDERS = {
  "Application Support", "Caches", "Preferences", "Logs", "Saved Application State", "HTTPStorages",
  "WebKit", "Containers", "Group Containers", "Application Scripts", "Cookies",
}
-- The display name claims a folder only in these, and never one named like a standard Library folder.
local NAME_FOLDERS = { ["Application Support"] = true, Caches = true, Logs = true }
local STANDARD = {}
for _, name in ipairs(FOLDERS) do
  STANDARD[name:lower()] = true
end
for _, name in ipairs({
  "Library", "Fonts", "Frameworks", "Keychains", "Mail", "Messages", "Safari", "LaunchAgents", "Developer",
  "Calendars", "Mobile Documents", "Sounds", "Spelling", "Services", "Shortcuts", "Metadata", "Daemon Containers",
}) do
  STANDARD[name:lower()] = true
end
local TEAM = "^" .. string.rep("[%u%d]", 10) .. "%."

-- Bundle identifiers by app path, read once: every search needs them for every installed app.
local ids = {}

local function installed()
  local dirs = { "/Applications", home .. "/Applications" }
  for _, dir in ipairs(luacast.config.app_dirs or {}) do
    dirs[#dirs + 1] = luacast.fs.expand(dir)
  end
  local apps = {}
  for _, dir in ipairs(dirs) do
    for _, entry in ipairs(luacast.fs.list(dir)) do
      local name = entry:match("^(.+)%.app$")
      if name then
        local path = dir .. "/" .. entry
        if ids[path] == nil then
          local id = (luacast.plist.read(path .. "/Contents/Info.plist") or {}).CFBundleIdentifier
          ids[path] = type(id) == "string" and id or false
        end
        if ids[path] then
          apps[#apps + 1] = { name = name, path = path, id = ids[path] }
        end
      end
    end
  end
  return apps
end

-- `entry` is `id` itself or a name inside its namespace: `id.` or `id-` followed by more.
local function within(id, entry)
  local after = entry:sub(#id + 1, #id + 1)
  return entry:sub(1, #id) == id and (after == "" or after == "." or after == "-")
end

local function claims(app, apps, folder, entry)
  local key = entry
  if folder == "Group Containers" then
    key = key:gsub(TEAM, ""):gsub("^group%.", "")
  end
  if within(app.id, key) then
    -- A longer installed identifier is more specific: dev.zed.Zed-Preview belongs to Zed Preview, not Zed.
    for _, other in ipairs(apps) do
      if #other.id > #app.id and within(other.id, key) then
        return false
      end
    end
    return true
  end
  local name = app.name:lower()
  if not NAME_FOLDERS[folder] or utf8.len(name) < 3 or STANDARD[name] or entry:lower() ~= name then
    return false
  end
  -- A name another installed app also has belongs to neither.
  for _, other in ipairs(apps) do
    if other.id ~= app.id and other.name:lower() == name then
      return false
    end
  end
  return true
end

local function row(app, apps, library)
  local found = {}
  for _, folder in ipairs(FOLDERS) do
    for _, entry in ipairs(luacast.fs.list(library .. "/" .. folder)) do
      if claims(app, apps, folder, entry) then
        found[#found + 1] = library .. "/" .. folder .. "/" .. entry
      end
    end
  end
  -- No sizes: `du` over a large container can take longer than the whole search may.
  local items = string.format("%d leftover item%s", #found, #found == 1 and "" or "s")
  return {
    title = "Uninstall " .. app.name,
    subtitle = items,
    run = function()
      local paths = table.concat(found, "\n")
      if not luacast.confirm(string.format("Move %s and %s to the Trash?\n\n%s\n%s", app.name, items, paths, app.path)) then
        return
      end
      local function running()
        return luacast.exec("/usr/bin/lsappinfo", { "find", "bundleid=" .. app.id }):find("ASN:") ~= nil
      end
      if running() then
        luacast.exec("/usr/bin/osascript",
          { "-e", "on run argv", "-e", "tell application id (item 1 of argv) to quit", "-e", "end run", app.id })
        for _ = 1, 50 do
          if not running() then
            break
          end
          luacast.sleep(100)
        end
        if running() then
          error(app.name .. " did not quit")
        end
      end
      -- The app goes last, so after a failure the uninstaller still finds it and can run again.
      for _, paths in ipairs({ found, { app.path } }) do
        if #paths > 0 then
          local _, status, err = luacast.exec("/usr/bin/trash", paths)
          if status ~= 0 then
            error("trash failed: " .. err)
          end
        end
      end
    end,
  }
end

return {
  keyword = "uninstall",
  keyword_only = true,
  search = function(q)
    if q == "" then
      return {}
    end
    local library = luacast.config.library_dir
    library = library and luacast.fs.expand(library) or home .. "/Library"
    local apps = installed()
    local found = {}
    for _, app in ipairs(apps) do
      local score = luacast.match(q, app.name)
      if score then
        found[#found + 1] = { app = app, score = score }
      end
    end
    local rows = {}
    for _, match in ipairs(luacast.best(found, #found)) do
      if #rows == 8 then
        break
      end
      -- Apps that live under /System, such as Safari through its link in /Applications, are never listed.
      if not luacast.fs.stat(match.app.path).real:find("^/System/") then
        rows[#rows + 1] = row(match.app, apps, library)
        rows[#rows].score = match.score
      end
    end
    return rows
  end,
}
