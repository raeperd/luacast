-- Clipboard history. The app hands `copied` each new copy of plain text, files or an image, and
-- the history is kept newest first in <data dir>/clipboard.json. An image is a PNG file in
-- <data dir>/clipboard, deleted when its entry leaves the history.
-- `clip <text>` lists the history, pinned entries first, then newest first;
-- Enter pastes the entry into the app in front: text as text, files as files, an image as an image.
-- Setting `clipboard_history` to false in the config stops recording and hides the history.

local color = require("color")

local LIMIT = 200
local file = luacast.dir .. "/clipboard.json"

-- Each entry is { text, kind, size, at, pinned }: `text` is the text, the files' paths one per
-- line, or the image's PNG file, and names the entry. A pinned entry is listed first, never moved
-- by a new copy and never dropped by the limit.
local function history()
  local saved = io.open(file)
  local entries = saved and luacast.json.decode(saved:read("a")) or {}
  if saved then
    saved:close()
  end
  for _, entry in ipairs(entries) do
    entry.kind = entry.kind or "text"
  end
  return entries
end

-- Saves what `change` returns for the history. A file that cannot be parsed is an error, so a
-- change never writes over it.
local function update(change)
  local before = history()
  local after, kept = change(before), {}
  for _, entry in ipairs(after) do
    kept[entry.text] = true
  end
  for _, entry in ipairs(before) do
    if entry.kind == "image" and not kept[entry.text] then
      os.remove(entry.text)
    end
  end
  local saved = assert(io.open(file, "w"))
  saved:write(luacast.json.encode(after))
  saved:close()
end

local function record(copy)
  update(function(entries)
    local kept, unpinned = { copy }, 1
    for _, entry in ipairs(entries) do
      if entry.text ~= copy.text then
        unpinned = unpinned + (entry.pinned and 0 or 1)
        if entry.pinned or unpinned <= LIMIT then
          kept[#kept + 1] = entry
        end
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

local function pin(text, pinned)
  update(function(entries)
    for _, entry in ipairs(entries) do
      if entry.text == text then
        entry.pinned = pinned
      end
    end
    return entries
  end)
end

local function forget(text)
  update(function(entries)
    local kept = {}
    for _, entry in ipairs(entries) do
      if entry.text ~= text then
        kept[#kept + 1] = entry
      end
    end
    return kept
  end)
end

local function age(at)
  local seconds = os.time() - at
  if seconds < 60 then
    return "just now"
  elseif seconds < 3600 then
    return seconds // 60 .. "m ago"
  elseif seconds < 86400 then
    return seconds // 3600 .. "h ago"
  end
  return seconds // 86400 .. "d ago"
end

return {
  keyword = "clip",
  keyword_only = true,
  copied = record,

  search = function(q)
    if luacast.config.clipboard_history == false then
      return {}
    end
    q = q:lower()
    -- `clip text …`, `clip file …` or `clip image …` lists only that kind.
    local word, rest = q:match("^(%a+)$"), ""
    if not word then
      word, rest = q:match("^(%a+)%s+(.*)$")
    end
    local kind = (word == "text" or word == "file" or word == "image") and word or nil
    if kind then
      q = rest
    end
    local rows = {}
    -- A colour's swatch is a one-colour SVG in the history's folder, kept while an entry has the colour.
    local swatches, kept = luacast.dir .. "/clipboard/colors/", {}
    local saved, entries = history(), {}
    for _, pinned in ipairs({ true, false }) do
      for _, entry in ipairs(saved) do
        if (entry.pinned == true) == pinned then
          entries[#entries + 1] = entry
        end
      end
    end
    for _, entry in ipairs(entries) do
      local lines = select(2, entry.text:gsub("\n", "")) + 1
      local first = entry.text:match("[^\n]*")
      -- An image is searched by its title, not by the path of its file.
      local title, subtitle, searched = first, lines .. (lines == 1 and " line" or " lines"), entry.text
      if entry.kind == "file" then
        title = lines == 1 and first:match("[^/]+$") or lines .. " files"
        subtitle = first:match("^(.*)/[^/]+$")
      elseif entry.kind == "image" then
        title = "Image " .. entry.size.width .. "×" .. entry.size.height
        subtitle, searched = "", title
      end
      local icon = entry.kind == "image" and entry.text or nil
      local r, g, b, notation = color.parse(entry.text)
      local notations = r and color.notations(r, g, b)
      if notations then
        local others = {}
        for _, name in ipairs({ "hex", "rgb", "hsl" }) do
          if name ~= notation then
            others[#others + 1] = notations[name]
          end
        end
        subtitle = table.concat(others, " · ")
        kept[notations.hex:sub(2) .. ".svg"] = true
        icon = swatches .. notations.hex:sub(2) .. ".svg"
      end
      if (not kind or entry.kind == kind) and searched:lower():find(q, 1, true) then
        if notations then
          local svg = '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">'
            .. '<rect width="16" height="16" rx="3" fill="%s"/></svg>'
          local file = io.open(icon, "w")
          if not file then
            luacast.exec("/bin/mkdir", { "-p", swatches })
            file = assert(io.open(icon, "w"))
          end
          file:write(svg:format(notations.hex))
          file:close()
        end
        rows[#rows + 1] = {
          title = title,
          subtitle = (entry.pinned and "Pinned · " or "") .. age(entry.at) .. (subtitle ~= "" and " · " .. subtitle or ""),
          icon = icon,
          run = function()
            luacast.paste(entry.text, entry.kind)
          end,
          actions = {
            {
              title = "Copy to Clipboard",
              run = function()
                luacast.clipboard.write(entry.text, entry.kind)
              end,
            },
            {
              title = "Paste as Plain Text",
              run = function()
                if entry.kind == "image" then
                  -- An image has no text, so it pastes as an image.
                  luacast.paste(entry.text, entry.kind)
                else
                  luacast.paste(entry.text:gsub("\r\n?", "\n"):match("^%s*(.-)%s*$"))
                end
              end,
            },
            {
              title = entry.pinned and "Unpin" or "Pin",
              run = function()
                pin(entry.text, not entry.pinned)
              end,
            },
            {
              title = "Delete Entry",
              run = function()
                forget(entry.text)
              end,
            },
          },
        }
      end
    end
    for _, name in ipairs(luacast.fs.list(swatches)) do
      if not kept[name] then
        os.remove(swatches .. name)
      end
    end
    return rows
  end,
}
