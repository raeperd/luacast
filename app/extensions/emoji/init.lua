-- `emoji <text>` lists matching emoji and symbols; Enter pastes the character into the app in front.
-- `emoji` alone lists the pinned emoji, then the most used ones.
local entries, by_char = {}, {}
for _, list in ipairs({ require("data"), require("symbols") }) do
  for _, item in ipairs(list) do
    local words = {}
    for word in item[3]:gmatch("[%w&]+") do words[#words + 1] = word end
    local entry = { char = item[1], name = item[2], keywords = item[3], light = item[4], words = words }
    entries[#entries + 1], by_char[entry.char] = entry, entry
  end
end

local tones = { light = "🏻", ["medium-light"] = "🏼", medium = "🏽", ["medium-dark"] = "🏾", dark = "🏿" }

-- Pins and use counts are kept by the emoji without a skin tone, so changing the tone keeps them.
local function row(entry, tone, pins)
  local char, pinned = tone and entry.light and entry.light:gsub("🏻", tone) or entry.char, false
  for _, pin in ipairs(pins) do pinned = pinned or pin == entry.char end
  return {
    title = char .. " " .. entry.name,
    subtitle = entry.keywords,
    run = function()
      local counts = luacast.store.get("counts") or {}
      counts[entry.char] = (counts[entry.char] or 0) + 1
      luacast.store.set("counts", counts)
      luacast.paste(char)
    end,
    actions = {
      { title = "Copy to Clipboard", copy = char },
      {
        title = pinned and "Unpin" or "Pin",
        run = function()
          local saved, out = luacast.store.get("pins") or {}, {}
          if pinned then
            for _, p in ipairs(saved) do if p ~= entry.char then out[#out + 1] = p end end
          else
            out = saved; out[#out + 1] = entry.char
          end
          luacast.store.set("pins", out)
        end,
      },
    },
  }
end

return {
  keyword = "emoji",
  keyword_only = true,
  search = function(q)
    local tone, pins = tones[luacast.config.skin_tone], luacast.store.get("pins") or {}
    q = q:lower()
    if q == "" then
      local results, shown, used = {}, {}, {}
      for _, char in ipairs(pins) do
        if by_char[char] then results[#results + 1], shown[char] = row(by_char[char], tone, pins), true end
      end
      for char, count in pairs(luacast.store.get("counts") or {}) do
        if by_char[char] and not shown[char] then used[#used + 1] = { char = char, count = count } end
      end
      table.sort(used, function(a, b) return a.count > b.count or a.count == b.count and a.char < b.char end)
      for i = 1, math.min(#used, 30) do results[#results + 1] = row(by_char[used[i].char], tone, pins) end
      return results
    end
    local matches, results = {}, {}
    for _, entry in ipairs(entries) do
      local score = luacast.match(q, entry.name, entry.words) or entry.keywords:find(q, 1, true) and 30
      if score then matches[#matches + 1] = { entry = entry, score = score } end
    end
    for i, m in ipairs(luacast.best(matches, 30)) do
      results[i] = row(m.entry, tone, pins)
      results[i].score = m.score
    end
    return results
  end,
}
