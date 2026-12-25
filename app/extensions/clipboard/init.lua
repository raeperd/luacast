-- Clipboard history: records text, files and PNG images in <data dir>/clipboard.json.
-- `clip <text>` lists pinned entries first, then newest first; Enter pastes into the front app.
-- The Clipboard History view shows the selected entry beside the list, and filters by kind.
local color = require("color")
local LIMIT, file = 200, luacast.dir .. "/clipboard.json"
local swatches = luacast.dir .. "/clipboard/colors/"
local SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" rx="3" fill="%s"/></svg>'
local cache, written_swatches = nil, {}

local function prune_swatches(kept)
  for _, name in ipairs(luacast.fs.list(swatches)) do
    if not kept[name] then os.remove(swatches .. name); written_swatches[name] = nil end
  end
end

local function prepare_entries(raw)
  local ordered, kept = {}, {}
  for _, pinned in ipairs({ true, false }) do
    for _, entry in ipairs(raw) do
      if (entry.pinned == true) == pinned then
        local text, kind = entry.text, entry.kind or "text"
        local nl = text:find("\n", 1, true)
        local first = nl and text:sub(1, nl - 1) or text
        local lines = nl and (select(2, text:gsub("\n", "")) + 1) or 1
        -- An image is searched by its title, not by the path of its file.
        local title, subtitle, searched = first, lines .. (lines == 1 and " line" or " lines"), text
        if kind == "file" then
          -- A copied disk is the path `/`, with neither a name nor a folder.
          title = lines == 1 and (first:match("[^/]+$") or first) or lines .. " files"
          subtitle = first:match("^(.*)/[^/]+$") or ""
        elseif kind == "image" then
          title, subtitle, searched = "Image " .. entry.size.width .. "×" .. entry.size.height, "", nil
          searched = title
        end
        local icon, hex, swatch_name = kind == "image" and text or nil, nil, nil
        -- Only short single-line strings can be a CSS colour notation (#RGB, #RRGGBB, rgb(...), hsl(...)).
        if #text <= 40 and not nl then
          local r, g, b, notation = color.parse(text)
          local notations = r and color.notations(r, g, b)
          if notations then
            local others = {}
            for _, name in ipairs({ "hex", "rgb", "hsl" }) do
              if name ~= notation then others[#others + 1] = notations[name] end
            end
            subtitle, hex = table.concat(others, " · "), notations.hex
            swatch_name = hex:sub(2) .. ".svg"
            kept[swatch_name], icon = true, swatches .. swatch_name
          end
        end
        ordered[#ordered + 1] = {
          text = text, kind = kind, at = entry.at, pinned = entry.pinned == true,
          title = title, subtitle_tail = subtitle ~= "" and " · " .. subtitle or "",
          searched_lower = searched:lower(), icon = icon, hex = hex, swatch_name = swatch_name,
          -- luacast.match makes several passes and, for non-ASCII text, copies of the name, and an
          -- entry can be megabytes; a typo or words apart are looked for only in the first 2,000 bytes,
          -- cut where a character starts.
          head = #searched > 2000 and searched:sub(1, utf8.offset(searched, 0, 2001) - 1) or searched,
        }
      end
    end
  end
  return ordered, kept
end

local function load_cache()
  local st = luacast.fs.stat(file)
  if not st then
    if not cache or cache.mtime ~= nil then
      prune_swatches({})
      cache = { mtime = nil, raw = {}, ordered = {}, kept = {} }
    end
    return cache
  end
  if cache and cache.mtime == st.modified then return cache end
  local saved = assert(io.open(file))
  local entries = luacast.json.decode(saved:read("a"))
  saved:close()
  for _, entry in ipairs(entries) do entry.kind = entry.kind or "text" end
  local ordered, kept = prepare_entries(entries)
  prune_swatches(kept)
  cache = { mtime = st.modified, raw = entries, ordered = ordered, kept = kept }
  return cache
end

-- Saves what `change` returns; a corrupt file errors rather than being overwritten.
local function update(change)
  local before = load_cache().raw
  local after, kept_texts = change(before), {}
  for _, entry in ipairs(after) do entry.kind = entry.kind or "text"; kept_texts[entry.text] = true end
  luacast.fs.write(file, luacast.json.encode(after))
  for _, entry in ipairs(before) do
    if entry.kind == "image" and not kept_texts[entry.text] then os.remove(entry.text) end
  end
  local st = luacast.fs.stat(file)
  local ordered, kept = prepare_entries(after)
  prune_swatches(kept)
  cache = { mtime = st and st.modified or nil, raw = after, ordered = ordered, kept = kept }
end

local function record(copy)
  update(function(entries)
    local kept, unpinned = { copy }, 1
    for _, entry in ipairs(entries) do
      if entry.text ~= copy.text then
        unpinned = unpinned + (entry.pinned and 0 or 1)
        if entry.pinned or unpinned <= LIMIT then kept[#kept + 1] = entry end
      elseif entry.pinned then
        return entries
      elseif copy.kind == "text" then
        -- Pasting a file entry as plain text copies its paths as text; that stays the file entry.
        copy.kind, copy.size = entry.kind, entry.size
      end
    end
    copy.at, copy.pinned = os.time(), false
    return kept
  end)
end

local function age(now, at)
  local s = now - at
  return s < 60 and "just now" or s < 3600 and s // 60 .. "m ago" or s < 86400 and s // 3600 .. "h ago" or s // 86400 .. "d ago"
end

local KINDS = { Text = "text", Files = "file", Images = "image" }
local KIND_NAMES = { text = "Text", file = "File", image = "Image" }

-- The view's pane: an image or file is shown as such, text as text, above what is known of it.
local function detail(item, now)
  local text, kind = item.text, item.kind
  local metadata = { { "Type", KIND_NAMES[kind] }, { "Copied", age(now, item.at) } }
  if kind == "text" then
    metadata[3] = { "Characters", tostring(utf8.len(text) or #text) }
    metadata[4] = { "Lines", tostring(select(2, text:gsub("\n", "")) + 1) }
    return { text = #text > 2000 and text:sub(1, utf8.offset(text, 0, 2001) - 1) or text, metadata = metadata }
  end
  return { image = kind == "image" and text or text:match("^[^\n]+"), metadata = metadata }
end

local function ensure_swatch(item)
  if written_swatches[item.swatch_name] then return end
  local f = io.open(item.icon, "w")
  if not f then luacast.fs.mkdir(swatches); f = assert(io.open(item.icon, "w")) end
  f:write(SVG:format(item.hex))
  f:close()
  written_swatches[item.swatch_name] = true
end

return {
  keyword = "clip",
  keyword_only = true,
  copied = record,
  -- Copied images are written into the folder by luacast itself, and older versions saved the history
  -- readable by other accounts.
  loaded = function()
    luacast.fs.mkdir(luacast.dir .. "/clipboard")
    luacast.exec("/bin/chmod", { "-R", "go=", file, luacast.dir .. "/clipboard" })
  end,
  view = {
    title = "Clipboard History", names = { "클립보드 기록" }, layout = "detail",
    filters = { "All Types", "Text", "Files", "Images" },
  },

  search = function(q, ctx)
    if luacast.config.clipboard_history == false then return {} end
    q = q:lower()
    -- `clip text …`, `clip file …` or `clip image …` lists only that kind.
    local word, rest = q:match("^(%a+)$"), ""
    if not word then word, rest = q:match("^(%a+)%s+(.*)$") end
    local kind = (word == "text" or word == "file" or word == "image") and word or nil
    if kind then q = rest end
    if ctx.filter and KINDS[ctx.filter] then kind = KINDS[ctx.filter] end

    -- Entries holding the query come first in history order, then those luacast.match finds with its last
    -- syllable still being typed (80, 60, 55), retyped in the other layout at the start of the text (39, 38),
    -- with the words apart (45) or a typo (30). Initials, letters in order and a word of one letter match
    -- some word of almost any long text, and so does the other layout at a word start (37): `we` is ㅈㄷ,
    -- the initials of 자동.
    local kept = { [80] = true, [60] = true, [55] = true, [45] = true, [39] = true, [38] = true, [30] = true }
    local fuzzy_ok = true
    for w in q:gmatch("%S+") do fuzzy_ok = fuzzy_ok and utf8.len(w) >= 2 end
    local found, fuzzy, now = {}, {}, os.time()
    for at, item in ipairs(load_cache().ordered) do
      if not kind or item.kind == kind then
        if q == "" or item.searched_lower:find(q, 1, true) then
          found[#found + 1] = item
        elseif fuzzy_ok then
          local score = luacast.match(q, item.head, nil, true)
          if kept[score] then fuzzy[#fuzzy + 1] = { item = item, score = score, at = at } end
        end
      end
    end
    table.sort(fuzzy, function(a, b) return a.score > b.score or (a.score == b.score and a.at < b.at) end)
    for _, hit in ipairs(fuzzy) do found[#found + 1] = hit.item end

    local rows = {}
    for _, item in ipairs(found) do
      if item.hex then ensure_swatch(item) end
      local text, entry_kind, pinned = item.text, item.kind, item.pinned
      rows[#rows + 1] = {
        title = item.title,
        subtitle = (pinned and "Pinned · " or "") .. age(now, item.at) .. item.subtitle_tail,
        icon = item.icon,
        primary = "Paste",
        learn = false,
        detail = ctx.view and detail(item, now) or nil,
        run = function() luacast.paste(text, entry_kind) end,
        actions = {
          { title = "Copy to Clipboard", run = function() luacast.clipboard.write(text, entry_kind) end },
          { title = "Paste as Plain Text", run = function()
            if entry_kind == "image" then luacast.paste(text, entry_kind)
            else luacast.paste(text:gsub("\r\n?", "\n"):match("^%s*(.-)%s*$")) end
          end },
          { title = pinned and "Unpin" or "Pin", keep_open = true, run = function()
            update(function(es)
              for _, e in ipairs(es) do if e.text == text then e.pinned = not pinned end end
              return es
            end)
            luacast.ui.refresh()
          end },
          { title = "Delete Entry", keep_open = true, run = function()
            update(function(es)
              local out = {}
              for _, e in ipairs(es) do if e.text ~= text then out[#out + 1] = e end end
              return out
            end)
            luacast.ui.refresh()
          end },
        },
      }
    end
    return rows
  end,
}
