-- Applications: the apps whose name, alias or bundle identifier matches the typed text, and with
-- nothing typed the favorites, the apps added in the last minutes and the ones opened before.
-- The scopes are read on every search, so an app installed while the launcher runs shows up at once.
local home = os.getenv("HOME")
local MAX_RESULTS = 8
-- Three recent opens lift a mid-word match over an unused prefix match.
local USAGE_BONUS_PER_OPEN, USAGE_BONUS_MAX = 10, 30
-- One recent pick for a text lifts a prefix match over an app opened more often from other searches.
local PICK_BONUS_PER_OPEN, PICK_BONUS_MAX = 25, 50
local HALF_LIFE_MS = 10 * 24 * 60 * 60 * 1000

-- `usage` is the opens per app path, whatever was typed; `picks` the opens per lowercased search
-- text, then per app path. An open is { count, at }: the decayed number of opens as of `at`, in
-- milliseconds since 1970.
local learned = {}
for _, name in ipairs({ "usage", "picks" }) do
  local file = io.open(luacast.dir .. "/" .. name .. ".json")
  local ok, saved = pcall(luacast.json.decode, file and file:read("a") or "")
  if file then
    file:close()
  end
  learned[name] = ok and type(saved) == "table" and saved ~= luacast.json.null and saved or {}
end

local function save(name)
  local opens = learned[name]
  local file = assert(io.open(luacast.dir .. "/" .. name .. ".json", "w"))
  file:write(next(opens) and luacast.json.encode(opens) or "{}")
  file:close()
end

local function now_ms()
  return os.time() * 1000
end

local function decayed(opens, path)
  local open = opens[path]
  return open and open.count * 0.5 ^ ((now_ms() - open.at) / HALF_LIFE_MS) or 0
end

local function count(opens, path)
  opens[path] = { count = decayed(opens, path) + 1, at = now_ms() }
end

-- Each scope is a folder, searched one level of subfolders deep, or a single `.app`.
-- The config's `app_dirs` are added to these; `~/` is the home folder.
local function scopes()
  local found = {}
  local named = os.getenv("LUACAST_APP_DIRS")
  if named then
    for scope in named:gmatch("[^:]+") do
      found[#found + 1] = scope
    end
  else
    found = {
      "/Applications",
      "/System/Applications",
      home .. "/Applications",
      "/System/Library/CoreServices/Applications",
      "/System/Library/CoreServices/Finder.app",
      -- Safari lives here; /Applications/Safari.app is a link to it.
      "/System/Cryptexes/App/System/Applications",
    }
  end
  for _, dir in ipairs(luacast.config.app_dirs or {}) do
    found[#found + 1] = luacast.fs.expand(dir)
  end
  return found
end

-- What each app's `Info.plist` says, by app path, as of the bundle's modification time: reading
-- every one on every keystroke is too slow.
local bundles = {}

local function bundle(path, name, modified)
  local known = bundles[path]
  if known and known.modified == modified then
    return known
  end
  local info = luacast.plist.read(path .. "/Contents/Info.plist") or {}
  local function text(key)
    return type(info[key]) == "string" and info[key] or nil
  end
  -- The names besides the file's own.
  local names = {}
  for _, key in ipairs({ "CFBundleDisplayName", "CFBundleName" }) do
    local other = text(key)
    if other and other:lower() ~= name:lower() and other ~= names[#names] then
      names[#names + 1] = other
    end
  end
  known = {
    modified = modified,
    id = text("CFBundleIdentifier"),
    names = names,
    version = text("CFBundleShortVersionString"),
  }
  bundles[path] = known
  return known
end

-- An app reachable through two scopes, or through a link, is listed once, under the first path found.
local function list()
  local config = { aliases = luacast.config.aliases or {}, hidden = {}, favorites = {} }
  for _, name in ipairs(luacast.config.hidden or {}) do
    config.hidden[name] = true
  end
  for at, name in ipairs(luacast.config.favorites or {}) do
    config.favorites[name] = config.favorites[name] or at
  end
  local apps, seen, copies = {}, {}, {}
  local function add(path)
    local stat = luacast.fs.stat(path)
    if not stat or seen[stat.real] then
      return
    end
    seen[stat.real] = true
    -- The file name without `.app`, by which the config names apps.
    local name = path:match("([^/]+)%.app$")
    if config.hidden[name] then
      return
    end
    local learnt = learned.usage[path] ~= nil
    for _, opens in pairs(learned.picks) do
      learnt = learnt or opens[path] ~= nil
    end
    copies[name] = (copies[name] or 0) + 1
    apps[#apps + 1] = {
      name = name,
      path = path,
      real = stat.real,
      alias = config.aliases[name],
      bundle = bundle(path, name, stat.modified),
      favorite = config.favorites[name],
      learned = learnt,
      new = os.time() - stat.added < 5 * 60,
      at = #apps,
    }
  end
  for _, scope in ipairs(scopes()) do
    if scope:match("%.app$") then
      add(scope)
    else
      for _, entry in ipairs(luacast.fs.list(scope)) do
        if entry:match("%.app$") then
          add(scope .. "/" .. entry)
        else
          for _, inner in ipairs(luacast.fs.list(scope .. "/" .. entry)) do
            if inner:match("%.app$") then
              add(scope .. "/" .. entry .. "/" .. inner)
            end
          end
        end
      end
    end
  end
  for _, app in ipairs(apps) do
    -- Another listed copy has the same name, so the subtitle tells them apart by version.
    app.duplicate = copies[app.name] > 1
  end
  return apps
end

-- The best of the name, the other names, the alias and the bundle identifier.
local function match(query, needle, app)
  local best = luacast.match(query, app.name, nil, true)
  local function consider(score)
    if score and (not best or score > best) then
      best = score
    end
  end
  for _, name in ipairs(app.bundle.names) do
    consider(luacast.match(query, name, nil, true))
  end
  if app.bundle.id then
    local id = app.bundle.id:lower()
    for _, form in ipairs({ id, id:match("^com%.(.*)$") }) do
      if form == needle then
        consider(100)
        break
      -- The start of an identifier counts only once a dot is typed, so `a` does not find every `apple.` app.
      elseif needle:find(".", 1, true) and form:sub(1, #needle) == needle then
        consider(30)
        break
      end
    end
  end
  if app.alias then
    -- The whole alias outranks any name match plus every learned bonus; its start ranks just above a name prefix.
    local alias = app.alias:lower()
    consider(alias == needle and 1000 or alias:sub(1, #needle) == needle and 85 or nil)
  end
  return best
end

-- The pid of each running app by the real path of its bundle, as Launch Services reports them.
-- Asking takes longer than the rest of a search, so a search asks at most once a second.
local pids, asked = {}, nil

local function running(now)
  if now or asked ~= os.time() then
    -- A search the user typed past ends inside `exec`, so the list is kept only once it is whole.
    local found = {}
    local listed = luacast.exec("/usr/bin/lsappinfo", { "list" })
    for path, pid, state in listed:gmatch('bundle path="([^\n]*)"%s*\n[^\n]*\n%s*pid = (%d+)([^\n]*)') do
      if not state:find("(terminated)", 1, true) then
        found[path] = pid
      end
    end
    pids = found
    asked = os.time()
  end
  return pids
end

-- Asks the app to quit, as its own Quit command does, and waits up to five seconds for it to end.
local function quit(app)
  local pid = running(true)[app.real]
  if not pid then
    return false
  end
  luacast.exec("/usr/bin/osascript", {
    "-l", "JavaScript", "-e",
    'ObjC.import("AppKit"); function run(argv) {'
      .. " $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(argv[0])).terminate }",
    pid,
  })
  for _ = 1, 50 do
    if select(2, luacast.exec("/bin/kill", { "-0", pid })) ~= 0 then
      asked = nil
      return true
    end
    luacast.sleep(100)
  end
  return false
end

local function favorites(change)
  local names = luacast.config.favorites or {}
  change(names)
  luacast.config.favorites = names
end

-- Show in Finder, Copy Path, Copy Bundle Identifier; Quit, Restart and Force Quit while it runs;
-- then the favorite actions, Hide from Search, and Reset Ranking once something was learned.
local function actions(app, pid)
  local list = {
    { title = "Show in Finder", run = function() luacast.open(app.path, "reveal") end },
    { title = "Copy Path", copy = app.path },
  }
  local function add(title, run)
    list[#list + 1] = { title = title, run = run }
  end
  if app.bundle.id then
    list[#list + 1] = { title = "Copy Bundle Identifier", copy = app.bundle.id }
  end
  if pid then
    add("Quit", function() quit(app) end)
    add("Restart", function()
      if quit(app) then
        luacast.open(app.path)
      end
    end)
    add("Force Quit", function()
      local pid = running(true)[app.real]
      if pid then
        luacast.exec("/bin/kill", { "-9", pid })
        asked = nil
      end
    end)
  end
  if app.favorite then
    add("Remove from Favorites", function()
      favorites(function(names)
        for at = #names, 1, -1 do
          if names[at] == app.name then
            table.remove(names, at)
          end
        end
      end)
    end)
    for _, move in ipairs({ { "Move Favorite Up", -1 }, { "Move Favorite Down", 1 } }) do
      add(move[1], function()
        favorites(function(names)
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
    add("Add to Favorites", function()
      favorites(function(names) names[#names + 1] = app.name end)
    end)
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
        if not next(opens) then
          learned.picks[text] = nil
        end
      end
      save("picks")
      save("usage")
    end)
  end
  return list
end

local function row(app, needle, pid)
  -- The path, after the alias when there is one and the version when another copy has the same name.
  local subtitle = { app.path }
  if app.duplicate and app.bundle.version then
    table.insert(subtitle, 1, app.bundle.version)
  end
  if app.alias then
    table.insert(subtitle, 1, app.alias)
  end
  return {
    title = app.name,
    subtitle = table.concat(subtitle, " · "),
    icon = app.path,
    score = app.score,
    actions = actions(app, pid),
    -- Opens the app and counts the open: for the app, and, after a search with text, for that text.
    run = function()
      luacast.open(app.path)
      -- Picks are saved first, so once usage.json shows the open, picks.json is final.
      if needle ~= "" then
        learned.picks[needle] = learned.picks[needle] or {}
        count(learned.picks[needle], app.path)
        save("picks")
      end
      count(learned.usage, app.path)
      save("usage")
    end,
  }
end

return {
  empty = true,
  search = function(q)
    local needle = q:lower()
    local apps = {}
    if q == "" then
      -- The favorites in their order, then the apps added in the last five minutes and not opened
      -- yet, so they show however many were opened, then the opened ones, most opened first.
      for _, app in ipairs(list()) do
        local opens = decayed(learned.usage, app.path)
        if app.favorite or learned.usage[app.path] or app.new then
          app.score = 0
          app.rank = app.favorite and { 1, app.favorite } or learned.usage[app.path] and { 3, -opens } or { 2, 0 }
          apps[#apps + 1] = app
        end
      end
    else
      local picked = {}
      for text, opens in pairs(learned.picks) do
        if text:sub(1, #needle) == needle then
          picked[#picked + 1] = opens
        end
      end
      for _, app in ipairs(list()) do
        local matched = match(q, needle, app)
        if matched then
          local picks = 0
          for _, opens in ipairs(picked) do
            picks = picks + decayed(opens, app.path)
          end
          app.score = matched
            + math.min(USAGE_BONUS_PER_OPEN * decayed(learned.usage, app.path), USAGE_BONUS_MAX)
            + math.min(PICK_BONUS_PER_OPEN * picks, PICK_BONUS_MAX)
          app.rank = { -app.score, #app.name, app.name }
          apps[#apps + 1] = app
        end
      end
    end
    table.sort(apps, function(a, b)
      for at, value in ipairs(a.rank) do
        if value ~= b.rank[at] then
          return value < b.rank[at]
        end
      end
      return a.at < b.at
    end)
    local rows = {}
    local pids = #apps > 0 and running() or {}
    for at = 1, math.min(MAX_RESULTS, #apps) do
      rows[at] = row(apps[at], needle, pids[apps[at].real])
    end
    return rows
  end,
}
