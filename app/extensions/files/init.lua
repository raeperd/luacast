-- File search: names in the home folder matching the typed text via Spotlight.
-- The Search Files view lists them beside a pane with each one's icon, place, kind, size and dates.
local home = os.getenv("HOME")
local home_pattern = "^" .. home:gsub("%p", "%%%0")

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

local function find(text, limit, view)
  local out, status = luacast.exec("mdfind", { "-name", text, "-onlyin", home })
  if status ~= 0 then return {} end
  local found, results = {}, {}
  for path in out:gmatch("[^\n]+") do
    if not (path .. "/"):find(home_pattern .. "/Library/") and not path:find("%.app/") then
      local folder, name = path:match("^(.*)/([^/]+)$")
      found[#found + 1] = { path = path, folder = folder, name = name, score = luacast.match(text, name) or 0 }
      if #found >= 200 then break end
    end
  end
  table.sort(found, function(a, b)
    if a.score ~= b.score then return a.score > b.score end
    return #a.path < #b.path or (#a.path == #b.path and a.path < b.path)
  end)
  for i = limit + 1, #found do found[i] = nil end
  if view and #found > 0 then details(found) end
  for i, f in ipairs(found) do
    results[i] = {
      title = f.name, subtitle = (f.folder:gsub(home_pattern, "~", 1)), primary = "Open",
      icon = view and f.path or nil, detail = f.detail, run = function() luacast.open(f.path) end,
    }
  end
  return results
end

return {
  keyword = "file",
  view = { title = "Search Files", layout = "detail" },
  search = function(q, ctx)
    if ctx.keyword then return q == "" and {} or find(q, 20, ctx.view) end
    if utf8.len(q) < 3 or luacast.config.files_in_launcher ~= true then return {} end
    local rows = find(q, 5)
    for _, row in ipairs(rows) do row.score = 30 end
    return rows
  end,
}
