-- System Actions: lock, sleep, volume, media keys, appearance, Trash and more, as launcher results.
local function osa(script) return { "/usr/bin/osascript", "-e", script } end

local function run(command)
  local out, status, stderr = luacast.exec(command[1], { table.unpack(command, 2) })
  if status ~= 0 then error(stderr ~= "" and stderr or command[1] .. " failed", 0) end
  return out
end

local function volume(change)
  return function()
    local now = tonumber(run(osa("output volume of (get volume settings)")))
    if not now then error("this sound output has no volume to set", 0) end
    run(osa("set volume output volume " .. change(now)))
  end
end

local function quit_all()
  local apps = run({ "/usr/bin/lsappinfo", "list" })
  for id, pid, state in apps:gmatch('bundleID="([^"\n]*)"%s*\n[^\n]*\n[^\n]*\n%s*pid = (%d+)([^\n]*)') do
    local in_dock = state:find('type="Foreground"', 1, true) and not state:find("(terminated)", 1, true)
    if in_dock and id ~= "com.apple.finder" and id ~= "dev.luacast.app" then luacast.quit(pid) end
  end
end

local function toggle_hidden_files()
  local shown = luacast.exec("/usr/bin/defaults", { "read", "com.apple.finder", "AppleShowAllFiles" }):match("^1") ~= nil
  run({ "/usr/bin/defaults", "write", "com.apple.finder", "AppleShowAllFiles", "-bool", tostring(not shown) })
  run({ "/usr/bin/killall", "Finder" })
end

local events = 'tell application "System Events" to '
-- { name, extra search words, command or function, ask confirmation? }
local actions = {
  { "Lock Screen", "", osa(events .. 'keystroke "q" using {control down, command down}') },
  { "Sleep", "", { "/usr/bin/pmset", "sleepnow" } },
  { "Sleep Displays", "screen monitor", { "/usr/bin/pmset", "displaysleepnow" } },
  { "Restart", "reboot", osa(events .. "restart"), true },
  { "Shut Down", "shutdown power off", osa(events .. "shut down"), true },
  { "Log Out", "logout sign out", osa(events .. "log out"), true },
  { "Show Screen Saver", "", function() luacast.open("/System/Library/CoreServices/ScreenSaverEngine.app") end },
  { "Play / Pause", "media music resume", function() luacast.media_key("play_pause") end },
  { "Next Track", "media music skip", function() luacast.media_key("next") end },
  { "Previous Track", "media music", function() luacast.media_key("previous") end },
  { "Toggle Mute", "volume sound", osa("set volume output muted not (output muted of (get volume settings))") },
  { "Turn Volume Up", "sound louder", volume(function(now) return (now // 5 + 1) * 5 end) },
  { "Turn Volume Down", "sound quieter", volume(function(now) return ((now + 4) // 5 - 1) * 5 end) },
  { "Toggle System Appearance", "dark mode light theme",
    osa(events .. "tell appearance preferences to set dark mode to not dark mode") },
  { "Hide All Apps Except Frontmost", "others",
    osa(events .. "set visible of every process whose visible is true and frontmost is false to false") },
  { "Unhide All Hidden Apps", "show",
    osa(events .. "set visible of every process whose background only is false and visible is false to true") },
  { "Quit All Applications", "close apps", quit_all, true },
  { "Open Trash", "bin", function() luacast.open(luacast.fs.expand("~/.Trash")) end },
  { "Empty Trash", "bin", osa('tell application "Finder" to empty trash'), true },
  { "Eject All Disks", "unmount drives volumes",
    osa('tell application "Finder" to eject (every disk whose ejectable is true and local volume is true)') },
  { "Toggle Hidden Files", "dotfiles finder show", toggle_hidden_files },
}
for _, level in ipairs({ 0, 25, 50, 75, 100 }) do
  actions[#actions + 1] = { "Set Volume to " .. level .. "%", "sound", osa("set volume output volume " .. level) }
end

return {
  search = function(q, context)
    q = q:lower()
    if #q < 2 then return {} end
    local rows = {}
    for _, action in ipairs(actions) do
      local score = luacast.match(q, action[1], { action[2] })
      if score then
        local name, _, command, ask = table.unpack(action)
        rows[#rows + 1] = {
          title = name, subtitle = "System Action", primary = "Run System Action", score = score,
          run = function()
            if ask and not luacast.confirm(name .. "?") then return end
            if type(command) == "function" then command() else run(command) end
          end,
        }
      end
    end
    return luacast.best(rows, 6, context.picks)
  end,
}
