-- System Actions: lock, sleep, volume, media keys, appearance, Trash and more, as launcher results.
local function osa(script) return { "/usr/bin/osascript", "-e", script } end

-- Posts a media key press (16 play/pause, 17 next, 18 previous) as the hardware key would.
local function media(key)
  return {
    "/usr/bin/osascript", "-l", "JavaScript", "-e",
    ([[ObjC.import("AppKit");
for (const flags of [0xa00, 0xb00]) {
  const e = $.NSEvent.otherEventWithTypeLocationModifierFlagsTimestampWindowNumberContextSubtypeData1Data2(
    14, $.NSMakePoint(0, 0), flags, 0, 0, $(), 8, (%d << 16) | flags, -1);
  $.CGEventPost(0, e.CGEvent);
}]]):format(key),
  }
end

local function volume(expr)
  return osa("set v to output volume of (get volume settings)\nset volume output volume " .. expr)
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
  { "Play / Pause", "media music resume", media(16) },
  { "Next Track", "media music skip", media(17) },
  { "Previous Track", "media music", media(18) },
  { "Toggle Mute", "volume sound", osa("set volume output muted not (output muted of (get volume settings))") },
  { "Turn Volume Up", "sound louder", volume("(v div 5 + 1) * 5") },
  { "Turn Volume Down", "sound quieter", volume("((v + 4) div 5 - 1) * 5") },
  { "Toggle System Appearance", "dark mode light theme",
    osa(events .. "tell appearance preferences to set dark mode to not dark mode") },
  { "Hide All Apps Except Frontmost", "others",
    osa(events .. "set visible of every process whose visible is true and frontmost is false to false") },
  { "Unhide All Hidden Apps", "show",
    osa(events .. "set visible of every process whose background only is false and visible is false to true") },
  { "Quit All Applications", "close apps", osa([[
tell application "System Events" to set ids to bundle identifier of every process ¬
  whose background only is false and name is not "Finder" and name is not "luacast"
repeat with id_ in ids
  try
    ignoring application responses
      tell application id (id_ as text) to quit
    end ignoring
  end try
end repeat]]), true },
  { "Open Trash", "bin", osa('tell application "Finder"\nopen trash\nactivate\nend tell') },
  { "Empty Trash", "bin", osa('tell application "Finder" to empty trash'), true },
  { "Eject All Disks", "unmount drives volumes",
    osa('tell application "Finder" to eject (every disk whose ejectable is true and local volume is true)') },
  { "Toggle Hidden Files", "dotfiles finder show", {
    "/bin/sh", "-c",
    '[ "$(/usr/bin/defaults read com.apple.finder AppleShowAllFiles 2>/dev/null)" = 1 ] && v=false || v=true; '
      .. "/usr/bin/defaults write com.apple.finder AppleShowAllFiles -bool $v && /usr/bin/killall Finder",
  } },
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
            if type(command) == "function" then return command() end
            local _, status, stderr = luacast.exec(command[1], { table.unpack(command, 2) })
            if status ~= 0 then error(stderr ~= "" and stderr or name .. " failed", 0) end
          end,
        }
      end
    end
    return luacast.best(rows, 6, context.picks)
  end,
}
