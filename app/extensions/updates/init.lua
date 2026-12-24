-- Asks luacast to look for a newer release of itself, and offers a restart into the one it downloaded.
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
    if update and update.state == "ready" then
      local score = q == "" and 0 or utf8.len(q) ~= 1
        and (luacast.match(q, "Restart to Update") or luacast.match_names(q, "Check for Updates", { "업데이트 확인" }))
      return score and { {
        title = "Restart to Update", subtitle = "luacast " .. update.version .. " is ready", button = "Restart to update",
        primary = "Restart", run = luacast.update.restart, keep_open = true, learn = false, score = score,
      } } or {}
    end
    local score = (utf8.len(q) or 0) > 1 and luacast.match_names(q, "Check for Updates", { "업데이트 확인" })
    if not score then return {} end
    return { {
      title = "Check for Updates", subtitle = update and says[update.state](update) or "luacast",
      primary = "Run Command", run = check_now, keep_open = update ~= nil, score = score,
    } }
  end,
}
