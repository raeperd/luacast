-- `emoji <text>` lists matching emoji and symbols; Enter pastes the character into the app in front.
-- `emoji` alone lists the pinned emoji, then the most used ones. The Search Emoji & Symbols view shows them
-- as a grid, then every emoji under its Unicode group.
local function title_case(text) return (text:gsub("(%a)([%w']*)", function(a, b) return a:upper() .. b end)) end

local entries, by_char, groups = {}, {}, { "All Categories" }
for n, list in ipairs({ require("data"), require("symbols") }) do
  for _, item in ipairs(list) do
    local kw, phrases = item[3], nil
    if kw:find("-", 1, true) then
      phrases = {}
      for part in kw:gmatch("[^%-]+") do phrases[#phrases + 1] = part end
    else
      phrases = { kw }
    end
    -- An emoji's keywords start with its Unicode group, such as `smileys & emotion`, and end with its subgroup.
    local group = n == 1 and title_case(kw:match("^(.*) %S+$") or kw) or "More Symbols"
    local entry = { char = item[1], name = item[2], keywords = kw, light = item[4], phrases = phrases, group = group }
    if groups[#groups] ~= group then groups[#groups + 1] = group end
    entries[#entries + 1], by_char[entry.char] = entry, entry
  end
end
for char, words in pairs(require("aliases")) do
  local entry = assert(by_char[char], "emoji alias for an unknown emoji: " .. char)
  entry.phrases[#entry.phrases + 1] = words
end

local tones = { light = "🏻", ["medium-light"] = "🏼", medium = "🏽", ["medium-dark"] = "🏾", dark = "🏿" }

-- Pins and use counts are kept by the emoji without a skin tone, so changing the tone keeps them.
-- A `section` makes the row a grid cell of the view.
local function row(entry, tone, pinned_set, section)
  local char, pinned = tone and entry.light and entry.light:gsub("🏻", tone) or entry.char, pinned_set[entry.char] == true
  return {
    title = section and title_case(entry.name) or char .. " " .. entry.name,
    id = entry.char,
    glyph = section and char or nil,
    section = section,
    subtitle = entry.keywords,
    primary = "Paste",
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

local match, find = luacast.match, string.find
local columns = 8

return {
  keyword = "emoji",
  keyword_only = true,
  view = {
    title = "Search Emoji & Symbols", names = { "이모지 및 기호", "이모티콘" }, layout = "grid",
    columns = columns, filters = groups,
  },
  search = function(q, context)
    local view = context.view
    -- A chosen category lists only its emoji, without pins or the most used.
    local only = context.filter ~= nil and context.filter ~= groups[1] and context.filter or nil
    local tone, pins, pinned_set = tones[luacast.config.skin_tone], luacast.store.get("pins") or {}, {}
    for _, pin in ipairs(pins) do pinned_set[pin] = true end
    q = q:lower()
    if only and q == "" then
      local results = {}
      for _, entry in ipairs(entries) do
        if entry.group == only then results[#results + 1] = row(entry, tone, pinned_set, only) end
      end
      return results
    end
    if q == "" then
      local results, shown, used = {}, {}, {}
      for _, char in ipairs(pins) do
        if by_char[char] then
          results[#results + 1], shown[char] = row(by_char[char], tone, pinned_set, view and "Pinned"), true
        end
      end
      for char, count in pairs(luacast.store.get("counts") or {}) do
        if by_char[char] and not shown[char] then used[#used + 1] = { char = char, count = count } end
      end
      table.sort(used, function(a, b) return a.count > b.count or a.count == b.count and a.char < b.char end)
      -- Two lines of the grid.
      for i = 1, math.min(#used, view and 2 * columns or 30) do
        results[#results + 1] = row(by_char[used[i].char], tone, pinned_set, view and "Frequently Used")
      end
      if view then
        for _, entry in ipairs(entries) do results[#results + 1] = row(entry, tone, pinned_set, entry.group) end
      end
      return results
    end
    local matches, results = {}, {}
    for _, entry in ipairs(entries) do
      -- `loose` is for the typo (30); a wrong-layout substring (34) and the letters in order (20) list too much.
      local score = match(q, entry.name, entry.phrases, true)
      if score == 34 or score == 20 then score = nil end
      score = score or find(entry.keywords, q, 1, true) and 30
      if score and (not only or entry.group == only) then
        matches[#matches + 1] = { id = entry.char, entry = entry, score = score }
      end
    end
    for i, m in ipairs(luacast.best(matches, view and 240 or 30, context.picks)) do
      results[i] = row(m.entry, tone, pinned_set, view and "Results")
      results[i].score = m.score
    end
    return results
  end,
}
