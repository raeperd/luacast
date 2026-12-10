-- File search: names in the home folder matching the typed text via Spotlight.
local home = os.getenv("HOME")
local home_pattern = "^" .. home:gsub("%p", "%%%0")
local library = home_pattern .. "/Library/"
-- Folders of generated or hidden files: a name in one ranks below the same match elsewhere.
local junk = { "/node_modules/", "/target/", "/build/", "/dist/", "/%." }

local function find(text, limit)
  local found = {}
  local function spotlight(loose, ...)
    local out, status =
      luacast.exec("mdfind", { "-onlyin", home, "-attr", "kMDItemLastUsedDate", "-attr", "kMDItemFSContentChangeDate", ... })
    if status ~= 0 then return end
    for line in out:gmatch("[^\n]+") do
      -- Dates print as "(null)" or "2025-01-31 09:00:00 +0000", so they compare as strings.
      local path, used, changed = line:match("^(.-)   kMDItemLastUsedDate = (.-)   kMDItemFSContentChangeDate = (.*)$")
      if not (path .. "/"):find(library) and not path:find("%.app/") then
        local folder, name = path:match("^(.*)/([^/]+)$")
        -- A name Spotlight matched but luacast.match does not, such as a decomposed one, still counts.
        local score = luacast.match(text, name, nil, loose) or not loose and 0
        if score then
          local in_junk, dirs = false, folder .. "/"
          for _, dir in ipairs(junk) do in_junk = in_junk or dirs:find(dir) ~= nil end
          found[#found + 1] =
            { path = path, folder = folder, name = name, score = score, junk = in_junk, used = used, changed = changed }
        end
      end
      -- A broad query such as "a" lists some 30,000 files, and scoring them all took longer than Spotlight.
      if #found >= 2000 then break end
    end
  end

  spotlight(false, "-name", text)
  if #found == 0 then
    -- -name finds the text only in one piece. Its letters in order also find a typo or initials, but only
    -- within one word: Spotlight's * does not cross a word boundary. \ " ' * ? are special in the quoted string.
    local letters = text:gsub(utf8.charpattern, function(c) return "*" .. c:gsub("[\\\"'*?]", "\\%0") end)
    spotlight(true, 'kMDItemFSName == "' .. letters .. '*"cd')
  end
  -- Last used is when someone opened the file; a change date is as often a checkout or a build.
  table.sort(found, function(a, b)
    if a.score ~= b.score then return a.score > b.score end
    if a.junk ~= b.junk then return b.junk end
    if a.used ~= b.used then return a.used > b.used end
    if a.changed ~= b.changed then return a.changed > b.changed end
    return #a.path < #b.path or (#a.path == #b.path and a.path < b.path)
  end)
  local results = {}
  for i = 1, math.min(limit, #found) do
    local f = found[i]
    results[i] = { title = f.name, subtitle = (f.folder:gsub(home_pattern, "~", 1)), run = function() luacast.open(f.path) end }
  end
  return results
end

return {
  keyword = "file",
  search = function(q, ctx)
    if ctx.keyword then return q == "" and {} or find(q, 20) end
    if utf8.len(q) < 3 or luacast.config.files_in_launcher ~= true then return {} end
    local rows = find(q, 5)
    for _, row in ipairs(rows) do row.score = 30 end
    return rows
  end,
}
