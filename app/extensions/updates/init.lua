-- Asks luacast to look for a newer release of itself, and says how that went.
local releases = "https://github.com/raeperd/luacast/releases"
local asked = 0

local function check()
  asked = os.time()
  luacast.update.check()
end

local function check_now()
  if luacast.update.state() then check() else luacast.open(releases) end
end

local says = {
  checking = function() return "Checking for updates…" end,
  downloading = function(update) return "Downloading luacast " .. update.version .. "…" end,
  ready = function(update) return "luacast " .. update.version .. " is downloaded" end,
  latest = function(update) return "luacast " .. update.version .. " is the latest version" end,
  failed = function(update) return "Could not update: " .. update.error end,
}

return {
  empty = true,
  loaded = check,
  search = function(q)
    local update = luacast.update.state()
    -- Extensions have no timer, so opening the launcher is what looks at the clock.
    if update and update.state ~= "ready" and os.time() - asked >= 3600 then check() end
    local score = (utf8.len(q) or 0) > 1 and luacast.match(q, "Check for Updates")
    if not score then return {} end
    return { {
      title = "Check for Updates", subtitle = update and says[update.state](update) or "luacast",
      primary = "Run Command", run = check_now, keep_open = update ~= nil, score = score,
    } }
  end,
}
