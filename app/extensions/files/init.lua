-- File search: names in the home folder matching the typed text via Spotlight.
local home = os.getenv("HOME")
local home_pattern = "^" .. home:gsub("%p", "%%%0")

local function find(text, limit)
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
