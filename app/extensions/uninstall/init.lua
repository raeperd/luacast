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
local TEAM, ids, apps_cache, lib_cache = "^" .. string.rep("[%u%d]", 10) .. "%.", {}, nil, {}

local function within(id, entry)
  local after = entry:byte(#id + 1)
  return entry:sub(1, #id) == id and (after == nil or after == 46 or after == 45)
end

-- First 1, 2, and 3 delimiter-bounded prefix segments (`a`, `a.b`, `a.b.c`) for bundle-id indexing.
local function id_segments(s)
  local s1 = s:match("^[^.%-]+")
  if not s1 then return nil, nil, nil end
  local s2 = s:match("^[^.%-]+%.[^.%-]+")
  return s1, s2, s2 and s:match("^[^.%-]+%.[^.%-]+%.[^.%-]+") or nil
end

local function installed()
  local dirs = { "/Applications", luacast.fs.expand("~/Applications") }
  for _, dir in ipairs(luacast.config.app_dirs or {}) do dirs[#dirs + 1] = luacast.fs.expand(dir) end
  local key = table.concat(dirs, "\0")
  if apps_cache and apps_cache.key == key then
    local valid = true
    for _, w in ipairs(apps_cache.watched) do
      local st = luacast.fs.stat(w.path)
      if (st and st.modified) ~= w.modified then valid = false; break end
    end
    if valid then return apps_cache.apps end
  end
  local watched, apps = {}, {}
  for _, dir in ipairs(dirs) do
    local dst = luacast.fs.stat(dir)
    watched[#watched + 1] = { path = dir, modified = dst and dst.modified or nil }
    if dst then
      for _, entry in ipairs(luacast.fs.list(dir)) do
        local name = entry:match("^(.+)%.app$")
        if name then
          local path = dir .. "/" .. entry
          if ids[path] == nil then
            local id = (luacast.plist.read(path .. "/Contents/Info.plist") or {}).CFBundleIdentifier
            ids[path] = type(id) == "string" and id or false
          end
          if ids[path] then
            local st, id, lower = luacast.fs.stat(path), ids[path], name:lower()
            local s1, s2, s3 = id_segments(id)
            apps[#apps + 1] = {
              name = name, name_lower = lower, path = path, real = st and st.real, id = id,
              seg_level = s3 and 3 or s2 and 2 or 1, seg_key = s3 or s2 or s1,
              system = st ~= nil and st.real:find("^/System/") ~= nil,
            }
          end
        end
      end
    end
  end
  local name_ids = {}
  for _, app in ipairs(apps) do
    local prev = name_ids[app.name_lower]
    name_ids[app.name_lower] = prev == nil and app.id or (prev == app.id and prev or false)
  end
  for _, app in ipairs(apps) do
    app.claim_name = utf8.len(app.name_lower) >= 3 and not STANDARD[app.name_lower] and name_ids[app.name_lower] == app.id
    local longer = nil
    for _, other in ipairs(apps) do
      if #other.id > #app.id and within(app.id, other.id) then
        longer = longer or {}
        longer[#longer + 1] = other.id
      end
    end
    app.longer_ids = longer
  end
  apps_cache = { key = key, watched = watched, apps = apps }
  return apps
end

local EMPTY_INDEX = { by_seg = { {}, {}, {} }, by_lower = {} }

local function folder_index(library, folder)
  local dir = library .. "/" .. folder
  local st = luacast.fs.stat(dir)
  if not st then lib_cache[dir] = nil; return EMPTY_INDEX end
  local cached = lib_cache[dir]
  if cached and cached.modified == st.modified then return cached.index end
  local is_group, is_name = folder == "Group Containers", NAME_FOLDERS[folder] == true
  local seg1, seg2, seg3, by_lower = {}, {}, {}, {}
  local function push(map, k, item)
    if not k then return end
    local list = map[k]
    if list then list[#list + 1] = item else map[k] = { item } end
  end
  for _, name in ipairs(luacast.fs.list(dir)) do
    local key = is_group and name:gsub(TEAM, ""):gsub("^group%.", "") or name
    local item = { path = dir .. "/" .. name, key = key }
    local s1, s2, s3 = id_segments(key)
    push(seg1, s1, item); push(seg2, s2, item); push(seg3, s3, item)
    if is_name then push(by_lower, name:lower(), item) end
  end
  local index = { by_seg = { seg1, seg2, seg3 }, by_lower = by_lower }
  lib_cache[dir] = { modified = st.modified, index = index }
  return index
end

local function collect_leftovers(picked, library)
  local found = {}
  for i = 1, #picked do found[i] = {} end
  for _, folder in ipairs(FOLDERS) do
    local is_name, index = NAME_FOLDERS[folder] == true, folder_index(library, folder)
    for i, app in ipairs(picked) do
      local list, seen = found[i], nil
      local candidates = app.seg_key and index.by_seg[app.seg_level][app.seg_key]
      if candidates then
        for _, entry in ipairs(candidates) do
          if within(app.id, entry.key) then
            local claimed = true
            if app.longer_ids then
              for _, other_id in ipairs(app.longer_ids) do
                if within(other_id, entry.key) then claimed = false; break end
              end
            end
            if claimed then
              list[#list + 1] = entry.path
              if is_name and app.claim_name then seen = seen or {}; seen[entry.path] = true end
            end
          end
        end
      end
      if is_name and app.claim_name then
        for _, entry in ipairs(index.by_lower[app.name_lower] or {}) do
          if not (seen and seen[entry.path]) then list[#list + 1] = entry.path end
        end
      end
    end
  end
  return found
end

local function row(app, found, score)
  local items = string.format("%d leftover item%s", #found, #found == 1 and "" or "s")
  return {
    title = "Uninstall " .. app.name,
    id = app.path,
    subtitle = items,
    primary = "Uninstall Application",
    score = score,
    run = function()
      local prompt = string.format("Move %s and %s to the Trash?\n\n%s\n%s", app.name, items, table.concat(found, "\n"), app.path)
      if not luacast.confirm(prompt) then return end
      -- A running app is listed by its real path, but macOS drops a leading /private from it.
      local function pid()
        local running = luacast.running()
        return running[app.real] or running[app.path]
      end
      local running_pid = pid()
      if running_pid then
        luacast.quit(running_pid)
        for _ = 1, 50 do if not pid() then break end luacast.sleep(100) end
        if pid() then error(app.name .. " did not quit") end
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
  search = function(q, context)
    if q == "" then return {} end
    local library, apps, found = luacast.fs.expand(luacast.config.library_dir or "~/Library"), installed(), {}
    for _, app in ipairs(apps) do
      if not app.system then
        local score = luacast.match(q, app.name)
        if score then found[#found + 1] = { id = app.path, app = app, score = score } end
      end
    end
    local best = luacast.best(found, 8, context.picks)
    if #best == 0 then return {} end
    local picked, rows = {}, {}
    for i, m in ipairs(best) do picked[i] = m.app end
    local leftovers = collect_leftovers(picked, library)
    for i, m in ipairs(best) do rows[i] = row(m.app, leftovers[i], m.score) end
    return rows
  end,
}
