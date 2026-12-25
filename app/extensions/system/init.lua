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
-- { name, extra search words, Korean names, command or function, ask confirmation? }
-- The first Korean name is made of the words macOS 26 uses, so Restart is 재시동; the rest are what people also type.
local actions = {
  { "Lock Screen", "", { "화면 잠금", "화면잠금", "잠금 화면" }, osa(events .. 'keystroke "q" using {control down, command down}') },
  { "Sleep", "", { "잠자기" }, { "/usr/bin/pmset", "sleepnow" } },
  { "Sleep Displays", "screen monitor", { "디스플레이 잠자기" }, { "/usr/bin/pmset", "displaysleepnow" } },
  { "Restart", "reboot", { "재시동", "재시작" }, osa(events .. "restart"), true },
  { "Shut Down", "shutdown power off", { "시스템 종료", "전원 끄기" }, osa(events .. "shut down"), true },
  { "Log Out", "logout sign out", { "로그아웃" }, osa(events .. "log out"), true },
  { "Show Screen Saver", "", { "화면 보호기 시작", "스크린세이버" },
    function() luacast.open("/System/Library/CoreServices/ScreenSaverEngine.app") end },
  { "Play / Pause", "media music resume", { "재생/일시 정지" }, function() luacast.media_key("play_pause") end },
  { "Next Track", "media music skip", { "다음 트랙", "다음 곡" }, function() luacast.media_key("next") end },
  { "Previous Track", "media music", { "이전 트랙", "이전 곡" }, function() luacast.media_key("previous") end },
  { "Toggle Mute", "volume sound", { "음소거", "소리 끔" },
    osa("set volume output muted not (output muted of (get volume settings))") },
  { "Turn Volume Up", "sound louder", { "음량 높이기", "볼륨 높이기" }, volume(function(now) return (now // 5 + 1) * 5 end) },
  { "Turn Volume Down", "sound quieter", { "음량 낮추기", "볼륨 낮추기" }, volume(function(now) return ((now + 4) // 5 - 1) * 5 end) },
  { "Toggle System Appearance", "dark mode light theme", { "화면 모드", "다크 모드" },
    osa(events .. "tell appearance preferences to set dark mode to not dark mode") },
  { "Hide All Apps Except Frontmost", "others", { "기타 가리기" },
    osa(events .. "set visible of every process whose visible is true and frontmost is false to false") },
  { "Unhide All Hidden Apps", "show", { "모두 보기" },
    osa(events .. "set visible of every process whose background only is false and visible is false to true") },
  { "Quit All Applications", "close apps", { "모든 앱 종료" }, quit_all, true },
  { "Open Trash", "bin", { "휴지통 열기" }, function() luacast.open(luacast.fs.expand("~/.Trash")) end },
  { "Empty Trash", "bin", { "휴지통 비우기" }, osa('tell application "Finder" to empty trash'), true },
  { "Eject All Disks", "unmount drives volumes", { "모두 추출" },
    osa('tell application "Finder" to eject (every disk whose ejectable is true and local volume is true)') },
  { "Toggle Hidden Files", "dotfiles finder show", { "가려진 파일 보기" }, toggle_hidden_files },
}
for _, level in ipairs({ 0, 25, 50, 75, 100 }) do
  actions[#actions + 1] = {
    "Set Volume to " .. level .. "%", "sound", { "음량 " .. level .. "%", "볼륨 " .. level .. "%" }, osa("set volume output volume " .. level),
  }
end

return {
  search = function(q, context)
    q = q:lower()
    if #q < 2 then return {} end
    local rows = {}
    for _, action in ipairs(actions) do
      local score = luacast.match_names(q, action[1], action[3], { action[2] })
      if score then
        local name, _, _, command, ask = table.unpack(action)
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
