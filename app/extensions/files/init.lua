-- File search: names in the home folder matching the typed text via Spotlight.
-- The Search Files view lists them beside a pane with each one's icon, place, kind, size and dates.
local home = os.getenv("HOME")
local home_pattern = "^" .. home:gsub("%p", "%%%0")
local library = home_pattern .. "/Library/"
-- Folders of generated or hidden files: a name in one ranks below the same match elsewhere.
local junk = { "/node_modules/", "/target/", "/build/", "/dist/", "/%." }

local function size_text(bytes)
  for _, unit in ipairs({ "bytes", "KB", "MB", "GB" }) do
    if bytes < 1000 or unit == "GB" then
      return (unit == "bytes" and "%d %s" or "%.1f %s"):format(bytes, unit)
    end
    bytes = bytes / 1000
  end
end

-- The detail pane of each found file, from one `stat` for all of them.
local function details(found)
  local args = { "-f", "%HT\t%z\t%SB\t%Sm", "-t", "%b %e, %Y at %H:%M" }
  for _, f in ipairs(found) do args[#args + 1] = f.path end
  local out = luacast.exec("/usr/bin/stat", args)
  local at = 0
  for line in out:gmatch("[^\n]+") do
    at = at + 1
    local f, kind, bytes, created, modified = found[at], line:match("^(.-)\t(%d+)\t(.-)\t(.*)$")
    if f and kind then
      local ext = f.name:match("%.([^.]+)$")
      kind = kind == "Directory" and "Folder" or ext and ext:upper() .. " File" or "File"
      f.detail = { image = f.path, metadata = {
        { "Name", f.name }, { "Where", (f.folder:gsub(home_pattern, "~", 1)) }, { "Type", kind },
        { "Size", size_text(tonumber(bytes)) }, { "Created", created }, { "Modified", modified },
      } }
    end
  end
end

local function find(text, limit, loose_too, picks, view)
  local found = {}
  local function spotlight(loose, ...)
    local out, status, _, truncated =
      luacast.exec("mdfind", { "-onlyin", home, "-attr", "kMDItemLastUsedDate", "-attr", "kMDItemFSContentChangeDate", ... })
    -- A broad query can print more than exec's 16 MiB cap; what came before the cut is still ranked.
    if status ~= 0 and not truncated then return end
    -- Every line is scored, as Spotlight's order says nothing of the match, but only the best of a
    -- broad query's thousands of lines get the full work below. A line that does not parse is one
    -- half of a name with a newline in it, and one without its newline was cut off at the cap.
    local classes, scores = {}, {}
    for line in out:gmatch("([^\n]+)\n") do
      local path, name = line:match("^(/.*/([^/]-))   kMDItemLastUsedDate = ")
      if path and not (path .. "/"):find(library) and not path:find("%.app/") then
        -- A name Spotlight matched but luacast.match does not, such as a decomposed one, still counts.
        local score = luacast.match(text, name, nil, loose) or not loose and 0
        if score then
          if not classes[score] then classes[score], scores[#scores + 1] = {}, score end
          table.insert(classes[score], line)
        end
      end
    end
    table.sort(scores, function(a, b) return a > b end)
    for _, score in ipairs(scores) do
      for i = 1, math.min(#classes[score], 2000 - #found) do
        local path, folder, name, used, changed = classes[score][i]:match(
          "^((/.*)/([^/]-))   kMDItemLastUsedDate = (.-)   kMDItemFSContentChangeDate = (.*)$"
        )
        if path then
          local in_junk, dirs = false, folder .. "/"
          for _, dir in ipairs(junk) do in_junk = in_junk or dirs:find(dir) ~= nil end
          -- Dates print as "(null)" or "2025-01-31 09:00:00 +0000": as strings, the later of the two
          -- is the later date, and "(null)" only when both are missing.
          local recent = used > changed and used or changed
          -- Opening "path/" succeeds only for a folder. A folder's dates change when an entry is added or
          -- removed, not when it is used, so ~/Downloads would lose on date to any project's downloads
          -- folder; a file's change date does say when it was edited, so a file in home keeps competing.
          local top = folder == home and io.open(path .. "/")
          if top then top:close() end
          found[#found + 1] =
            { path = path, folder = folder, name = name, score = score, junk = in_junk, top = not not top, recent = recent }
        end
      end
    end
  end

  spotlight(false, "-name", text)
  if #found == 0 and loose_too then
    -- -name finds the text only in one piece. Its letters in order also find a typo or initials, but only
    -- within one word: Spotlight's * does not cross a word boundary. \ " ' * ? are special in the quoted string.
    local letters = text:gsub(utf8.charpattern, function(c) return "*" .. c:gsub("[\\\"'*?]", "\\%0") end)
    spotlight(true, 'kMDItemFSName == "' .. letters .. '*"cd')
  end
  -- Most files have no last-used date, which is set only when an app opens one through LaunchServices,
  -- so a file edited today must not lose to one opened once years ago.
  table.sort(found, function(a, b)
    -- Rows are listed at one flat score, so the engine's learned boost ranks a picked file first among the
    -- files: the cut must keep it whatever its match score.
    local pa, pb = picks[a.path] or 0, picks[b.path] or 0
    if pa ~= pb then return pa > pb end
    if a.score ~= b.score then return a.score > b.score end
    if a.junk ~= b.junk then return b.junk end
    if a.top ~= b.top then return a.top end
    if a.recent ~= b.recent then return a.recent > b.recent end
    return #a.path < #b.path or (#a.path == #b.path and a.path < b.path)
  end)
  local results = {}
  for i = limit + 1, #found do found[i] = nil end
  if view and #found > 0 then details(found) end
  for i, f in ipairs(found) do
    results[i] = {
      id = f.path, title = f.name, subtitle = (f.folder:gsub(home_pattern, "~", 1)), primary = "Open",
      icon = view and f.path or nil, detail = f.detail, run = function() luacast.open(f.path) end,
    }
  end
  return results
end

return {
  keyword = "file",
  view = { title = "Search Files", names = { "파일 검색", "파일 찾기" }, layout = "detail" },
  search = function(q, ctx)
    if ctx.keyword then return q == "" and {} or find(q, 20, true, ctx.picks, ctx.view) end
    if utf8.len(q) < 3 or luacast.config.files_in_launcher ~= true then return {} end
    local rows = find(q, 5, false, ctx.picks)
    for _, row in ipairs(rows) do row.score = 30 end
    return rows
  end,
}
