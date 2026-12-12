-- Applications: the apps whose name, alias or bundle identifier matches the typed text, and with
-- nothing typed the favorites, the apps added in the last minutes and the ones opened before.
-- The scopes are read on every search, so an app installed while the launcher runs shows up at once.
local MAX_RESULTS = 8
local USAGE_BONUS_PER_OPEN, USAGE_BONUS_MAX = 10, 30
local PICK_BONUS_PER_OPEN, PICK_BONUS_MAX = 25, 50
local HALF_LIFE_MS = 10 * 24 * 60 * 60 * 1000

-- `usage`: opens per app path; `picks`: opens per lowercased query then path. Each open is { count, at }.
local learned = {}
for _, name in ipairs({ "usage", "picks" }) do
  local file = io.open(luacast.dir .. "/" .. name .. ".json")
  local ok, saved = pcall(luacast.json.decode, file and file:read("a") or "")
  if file then file:close() end
  learned[name] = ok and type(saved) == "table" and saved ~= luacast.json.null and saved or {}
end

local function save(name)
  local file = assert(io.open(luacast.dir .. "/" .. name .. ".json", "w"))
  file:write(luacast.json.encode(luacast.json.object(learned[name])))
  file:close()
end

local function decayed(opens, path)
  local open = opens[path]
  return open and open.count * 0.5 ^ ((os.time() * 1000 - open.at) / HALF_LIFE_MS) or 0
end

local function count(opens, path)
  opens[path] = { count = decayed(opens, path) + 1, at = os.time() * 1000 }
end

local function scopes()
  local found, named = {}, os.getenv("LUACAST_APP_DIRS")
  if named then
    for scope in named:gmatch("[^:]+") do found[#found + 1] = scope end
  else
    found = {
      "/Applications",
      "/System/Applications",
      luacast.fs.expand("~/Applications"),
      "/System/Library/CoreServices/Applications",
      "/System/Library/CoreServices/Finder.app",
      -- Safari lives here; /Applications/Safari.app is a link to it.
      "/System/Cryptexes/App/System/Applications",
    }
  end
  for _, dir in ipairs(luacast.config.app_dirs or {}) do found[#found + 1] = luacast.fs.expand(dir) end
  return found
end

-- The languages the user types, for the localized app names: LUACAST_LANGUAGES (colon-separated tags,
-- for tests), else the preferred languages and those of the enabled input sources. Each language is the
-- list of InfoPlist.loctable keys and .lproj folder names to try, first found wins. English is left out:
-- its names are the file and Info.plist names, so reading it only costs time.
local INPUT_SOURCE_LANGUAGES = {
  ["com.apple.inputmethod.Korean"] = "ko",
  ["com.apple.inputmethod.Kotoeri"] = "ja",
  ["com.apple.inputmethod.Japanese"] = "ja",
  ["com.apple.inputmethod.SCIM"] = "zh-Hans",
  ["com.apple.inputmethod.TCIM"] = "zh-Hant",
}
local languages = {}
do
  local tags, named = {}, os.getenv("LUACAST_LANGUAGES")
  if named then
    for tag in named:gmatch("[^:]+") do tags[#tags + 1] = tag end
  else
    local global = luacast.plist.read(luacast.fs.expand("~/Library/Preferences/.GlobalPreferences.plist")) or {}
    for _, tag in ipairs(type(global.AppleLanguages) == "table" and global.AppleLanguages or {}) do tags[#tags + 1] = tag end
    local toolbox = luacast.plist.read(luacast.fs.expand("~/Library/Preferences/com.apple.HIToolbox.plist")) or {}
    for _, source in ipairs(type(toolbox.AppleEnabledInputSources) == "table" and toolbox.AppleEnabledInputSources or {}) do
      local id = type(source) == "table" and (source["Input Mode"] or source["Bundle ID"])
      for prefix, tag in pairs(INPUT_SOURCE_LANGUAGES) do
        if type(id) == "string" and id:find(prefix, 1, true) == 1 then tags[#tags + 1] = tag end
      end
    end
  end
  local seen = { en = true }
  for _, tag in ipairs(tags) do
    local key = tag:gsub("-", "_")
    local base, script = key:match("^%a+"), key:match("^zh_Han[st]")
    if not seen[key] and not seen[base] then
      seen[key], seen[base] = true, not script or nil
      local keys = { key }
      if script then
        keys[#keys + 1] = script == "zh_Hans" and "zh_CN" or "zh_TW"
        keys[#keys + 1] = script:gsub("_", "-")
      end
      if base ~= key then keys[#keys + 1] = base end
      languages[#languages + 1] = keys
    end
  end
end

-- Cached Info.plist fields per app path, invalidated by bundle mtime.
local bundles = {}
local function bundle(path, name, modified)
  local known = bundles[path]
  if known and known.modified == modified then return known end
  local info = luacast.plist.read(path .. "/Contents/Info.plist") or {}
  local function text(k) return type(info[k]) == "string" and info[k] or nil end
  local names, localized, seen = {}, {}, { [name:lower()] = true }
  local function add(into, other)
    if type(other) == "string" and not seen[other:lower()] then
      seen[other:lower()] = true
      into[#into + 1] = other
    end
  end
  add(names, text("CFBundleDisplayName"))
  add(names, text("CFBundleName"))
  -- System apps keep every localization in one InfoPlist.loctable; other apps have <lang>.lproj folders.
  local resources = path .. "/Contents/Resources/"
  local loctable = languages[1] and luacast.plist.read(resources .. "InfoPlist.loctable")
  for _, keys in ipairs(languages) do
    for _, key in ipairs(keys) do
      local strings = loctable and loctable[key]
        or not loctable and luacast.plist.read(resources .. key .. ".lproj/InfoPlist.strings")
      if type(strings) == "table" then
        add(localized, strings.CFBundleDisplayName)
        add(localized, strings.CFBundleName)
        break
      end
    end
  end
  local id = text("CFBundleIdentifier")
  local id_lower = id and id:lower() or nil
  known = {
    modified = modified, id = id, id_lower = id_lower,
    id_no_com = id_lower and id_lower:match("^com%.(.*)$") or nil,
    names = names, localized = localized, version = text("CFBundleShortVersionString"),
  }
  bundles[path] = known
  return known
end

local learned_paths = {}
for path in pairs(learned.usage) do learned_paths[path] = true end
for _, opens in pairs(learned.picks) do for path in pairs(opens) do learned_paths[path] = true end end

-- Cache discovered apps while scope folders and their subfolders keep the same modification times.
local scan_cache = nil
local function scan_apps()
  local scope_list = scopes()
  local key = table.concat(scope_list, "\0")
  if scan_cache and scan_cache.key == key then
    local valid = true
    for _, w in ipairs(scan_cache.watched) do
      local st = luacast.fs.stat(w.path)
      if (st and st.modified) ~= w.modified then valid = false; break end
    end
    if valid then return scan_cache.apps end
  end
  local watched, apps, seen = {}, {}, {}
  local function watch(path)
    local st = luacast.fs.stat(path)
    watched[#watched + 1] = { path = path, modified = st and st.modified or nil }
    return st
  end
  local function add(path, st)
    st = st or luacast.fs.stat(path)
    if not st or seen[st.real] then return end
    seen[st.real] = true
    local name = path:match("([^/]+)%.app$")
    apps[#apps + 1] = { name = name, path = path, real = st.real, added = st.added, bundle = bundle(path, name, st.modified) }
  end
  for _, scope in ipairs(scope_list) do
    local st = watch(scope)
    if scope:match("%.app$") then add(scope, st)
    elseif st then
      for _, entry in ipairs(luacast.fs.list(scope)) do
        local path = scope .. "/" .. entry
        if entry:match("%.app$") then add(path)
        else
          local inner_list = luacast.fs.list(path)
          if #inner_list > 0 then
            watch(path)
            for _, inner in ipairs(inner_list) do
              if inner:match("%.app$") then add(path .. "/" .. inner) end
            end
          else
            -- Watch empty subdirectories too so adding an app to one invalidates the cache.
            local sub = luacast.fs.stat(path)
            if sub then watched[#watched + 1] = { path = path, modified = sub.modified } end
          end
        end
      end
    end
  end
  scan_cache = { key = key, watched = watched, apps = apps }
  return apps
end

local function list()
  local aliases, hidden, favorites = luacast.config.aliases or {}, {}, {}
  for _, name in ipairs(luacast.config.hidden or {}) do hidden[name] = true end
  for at, name in ipairs(luacast.config.favorites or {}) do favorites[name] = favorites[name] or at end
  local now, apps, copies = os.time(), {}, {}
  for _, raw in ipairs(scan_apps()) do
    local name = raw.name
    if not hidden[name] then
      copies[name] = (copies[name] or 0) + 1
      apps[#apps + 1] = {
        name = name, path = raw.path, real = raw.real, alias = aliases[name],
        bundle = raw.bundle, favorite = favorites[name],
        learned = learned_paths[raw.path] == true, new = now - raw.added < 5 * 60, at = #apps,
      }
    end
  end
  for _, app in ipairs(apps) do app.duplicate = copies[app.name] > 1 end
  return apps
end

-- Returns the score and whether it came from a localized name.
local function match(query, needle, has_dot, app)
  local best, localized = luacast.match(query, app.name, nil, true), false
  local function consider(s, from_localized)
    if s and (not best or s > best) then best, localized = s, from_localized end
  end
  for _, name in ipairs(app.bundle.names) do consider(luacast.match(query, name, nil, true), false) end
  -- A localized name ranks under the names an app is filed under, from their initials up: capped here, so it
  -- cannot outscore the app's own name and drag the app down to the cap below, and in `search` after the usage
  -- bonus, so Maps' 지도 stays under 네이버 지도 however often Maps was opened.
  for _, name in ipairs(app.bundle.localized) do
    local s = luacast.match(query, name, nil, true)
    consider(s and math.min(s, 49), true)
  end
  local id = app.bundle.id_lower
  if id then
    if id == needle or app.bundle.id_no_com == needle then consider(100)
    -- Prefix match on an identifier requires a dot, so `a` does not match every `apple.*` app.
    elseif has_dot and (id:sub(1, #needle) == needle or (app.bundle.id_no_com and app.bundle.id_no_com:sub(1, #needle) == needle)) then
      consider(30)
    end
  end
  if app.alias then
    local alias = app.alias:lower()
    consider(alias == needle and 1000 or alias:sub(1, #needle) == needle and 85 or nil)
  end
  return best, localized
end

-- Running app pids keyed by bundle real path, refreshed at most once per second.
local pids, asked = {}, nil
local function running(now)
  if now or asked ~= os.time() then
    local fast = luacast.running and luacast.running()
    if fast then
      pids = fast
    else
      local found = {}
      for path, pid, state in luacast.exec("/usr/bin/lsappinfo", { "list" }):gmatch('bundle path="([^\n]*)"%s*\n[^\n]*\n%s*pid = (%d+)([^\n]*)') do
        if not state:find("(terminated)", 1, true) then found[path] = pid end
      end
      pids = found
    end
    asked = os.time()
  end
  return pids
end

local function quit(app)
  local pid = running(true)[app.real]
  if not pid then return false end
  luacast.exec("/usr/bin/osascript", {
    "-l", "JavaScript", "-e",
    'ObjC.import("AppKit"); function run(argv) { $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(argv[0])).terminate }',
    pid,
  })
  for _ = 1, 50 do
    if select(2, luacast.exec("/bin/kill", { "-0", pid })) ~= 0 then asked = nil; return true end
    luacast.sleep(100)
  end
  return false
end

local function edit_favorites(change)
  local names = luacast.config.favorites or {}
  change(names)
  luacast.config.favorites = names
end

local function actions(app, pid)
  local items = {
    { title = "Show in Finder", run = function() luacast.open(app.path, "reveal") end },
    { title = "Copy Path", copy = app.path },
  }
  local function add(title, run) items[#items + 1] = { title = title, run = run } end
  if app.bundle.id then items[#items + 1] = { title = "Copy Bundle Identifier", copy = app.bundle.id } end
  if pid then
    add("Quit", function() quit(app) end)
    add("Restart", function() if quit(app) then luacast.open(app.path) end end)
    add("Force Quit", function()
      local p = running(true)[app.real]
      if p then luacast.exec("/bin/kill", { "-9", p }); asked = nil end
    end)
  end
  if app.favorite then
    add("Remove from Favorites", function()
      edit_favorites(function(names)
        for at = #names, 1, -1 do if names[at] == app.name then table.remove(names, at) end end
      end)
    end)
    for _, move in ipairs({ { "Move Favorite Up", -1 }, { "Move Favorite Down", 1 } }) do
      add(move[1], function()
        edit_favorites(function(names)
          for at, name in ipairs(names) do
            if name == app.name then
              local to = math.max(1, math.min(#names, at + move[2]))
              names[at], names[to] = names[to], names[at]
              return
            end
          end
        end)
      end)
    end
  else
    add("Add to Favorites", function() edit_favorites(function(names) names[#names + 1] = app.name end) end)
  end
  add("Hide from Search", function()
    local hidden = luacast.config.hidden or {}
    hidden[#hidden + 1] = app.name
    luacast.config.hidden = hidden
  end)
  if app.learned then
    add("Reset Ranking", function()
      learned.usage[app.path] = nil
      for text, opens in pairs(learned.picks) do
        opens[app.path] = nil
        if not next(opens) then learned.picks[text] = nil end
      end
      learned_paths[app.path] = nil
      save("picks"); save("usage")
    end)
  end
  return items
end

local function row(app, needle, pid)
  -- A row is the app's name alone; only two copies of one app need their version and path to tell them apart.
  local subtitle = { app.alias }
  if app.duplicate then
    if app.bundle.version then subtitle[#subtitle + 1] = app.bundle.version end
    subtitle[#subtitle + 1] = app.path
  end
  return {
    title = app.name, subtitle = table.concat(subtitle, " · "), icon = app.path,
    score = app.score, actions = actions(app, pid),
    run = function()
      luacast.open(app.path)
      -- Picks save before usage, so once usage.json shows the open, picks.json is final.
      if needle ~= "" then
        learned.picks[needle] = learned.picks[needle] or {}
        count(learned.picks[needle], app.path)
        learned_paths[app.path] = true
        save("picks")
      end
      count(learned.usage, app.path)
      learned_paths[app.path] = true
      save("usage")
    end,
  }
end

-- macOS takes a while to draw an app's icon, so every app's icon starts loading now rather than when
-- its row first shows, which left the first search's rows blank.
do
  local paths = {}
  for at, app in ipairs(list()) do paths[at] = app.path end
  luacast.ui.preload_icons(paths)
end

return {
  empty = true,
  search = function(q)
    local needle, apps = q:lower(), {}
    if q == "" then
      for _, app in ipairs(list()) do
        if app.favorite or learned.usage[app.path] or app.new then
          app.score = 0
          app.rank = app.favorite and { 1, app.favorite }
            or learned.usage[app.path] and { 3, -decayed(learned.usage, app.path) } or { 2, 0 }
          apps[#apps + 1] = app
        end
      end
    else
      local picked = {}
      for text, opens in pairs(learned.picks) do
        if text:sub(1, #needle) == needle then picked[#picked + 1] = opens end
      end
      local has_dot = needle:find(".", 1, true) ~= nil
      for _, app in ipairs(list()) do
        local matched, localized = match(q, needle, has_dot, app)
        if matched then
          local picks = 0
          for _, opens in ipairs(picked) do picks = picks + decayed(opens, app.path) end
          app.score = matched
            + math.min(USAGE_BONUS_PER_OPEN * decayed(learned.usage, app.path), USAGE_BONUS_MAX)
            + math.min(PICK_BONUS_PER_OPEN * picks, PICK_BONUS_MAX)
          if localized then app.score = math.min(app.score, 49) end
          app.rank = { -app.score, #app.name, app.name }
          apps[#apps + 1] = app
        end
      end
    end
    table.sort(apps, function(a, b)
      for at, v in ipairs(a.rank) do if v ~= b.rank[at] then return v < b.rank[at] end end
      return a.at < b.at
    end)
    local rows, live = {}, #apps > 0 and running() or {}
    for at = 1, math.min(MAX_RESULTS, #apps) do rows[at] = row(apps[at], needle, live[apps[at].real]) end
    return rows
  end,
}
