-- Web search: a last row that searches the web for any text, and first words that search one site.
-- It only builds the address, so nothing typed leaves the Mac before Enter opens it.

-- `"web_searches"` in config.json replaces this table. `%s` is the text, and `%l` the language to
-- translate it to. The key `*` is the last row's site: without it there is no last row.
local defaults = {
  ["*"] = "https://www.google.com/search?q=%s",
  g = "https://www.google.com/search?q=%s",
  nv = "https://search.naver.com/search.naver?query=%s",
  tr = "https://translate.google.com/?sl=auto&tl=%l&op=translate&text=%s",
}

local function row(template, text, title, score)
  -- The first bytes of a Hangul syllable in UTF-8.
  local korean = text:find("[\xEA-\xED]")
  return {
    title = title:format(text), subtitle = template:match("^%a+://([^/]+)"), primary = "Open Link", score = score,
    -- The text is content, not a search to learn a pick from.
    learn = false,
    url = template:gsub("%%[sl]", { ["%s"] = luacast.url.encode(text), ["%l"] = korean and "en" or "ko" }),
  }
end

return {
  search = function(q)
    local searches = luacast.config.web_searches or defaults
    -- Not `keywords`, which would hide every other extension's rows: `g drive` still finds Google Drive.
    local word, text = q:match("^(%S+)%s+(.+)$")
    if word and word ~= "*" and searches[word] then
      return { row(searches[word], text, "Search for “%s”", 150) }
    end
    -- Below every other row: a match scores 20 or more.
    return searches["*"] and { row(searches["*"], q, "Search the web for “%s”", -1) } or {}
  end,
}
