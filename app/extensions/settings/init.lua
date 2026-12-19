-- System Settings panes: { name, URL id, extra search words, Korean name }. Every URL was checked on macOS 26.
-- The Korean names are the ones macOS 26 shows, from the pane bundles' loctables, plus 와이파이 and 블루투스,
-- which Apple leaves in Latin letters. A static table, because mapping pane ids to the 241 pane bundles at
-- run time means reading hundreds of property lists.
local panes = {
  { "Wi-Fi", "com.apple.wifi-settings-extension", { "wifi", "wireless", "internet" }, "와이파이" },
  { "Bluetooth", "com.apple.BluetoothSettings", { "headphones", "airpods" }, "블루투스" },
  { "Network", "com.apple.Network-Settings.extension", { "ethernet", "proxy", "dns", "internet" }, "네트워크" },
  { "VPN", "com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension", { "tunnel" } },
  { "Notifications", "com.apple.Notifications-Settings.extension", { "alerts", "banners" }, "알림" },
  { "Sound", "com.apple.Sound-Settings.extension", { "audio", "volume", "speaker", "output", "input" }, "사운드" },
  { "Focus", "com.apple.Focus-Settings.extension", { "do not disturb", "dnd" }, "집중 모드" },
  { "Screen Time", "com.apple.Screen-Time-Settings.extension", { "parental", "limits" }, "스크린 타임" },
  { "General", "com.apple.systempreferences.GeneralSettings", { "preferences", "settings" }, "일반" },
  { "About", "com.apple.SystemProfiler.AboutExtension", { "serial", "version", "this mac" }, "정보" },
  { "Software Update", "com.apple.Software-Update-Settings.extension", { "upgrade", "macos" }, "소프트웨어 업데이트" },
  { "Storage", "com.apple.settings.Storage", { "disk", "space" }, "저장 공간" },
  { "AirDrop & Continuity", "com.apple.AirDrop-Handoff-Settings.extension", { "handoff", "airplay" }, "AirDrop 및 연속성" },
  { "Login Items & Extensions", "com.apple.LoginItems-Settings.extension", { "startup", "autostart", "launch" }, "로그인 항목" },
  { "Language & Region", "com.apple.Localization-Settings.extension", { "locale", "country" }, "언어 및 지역" },
  { "Date & Time", "com.apple.Date-Time-Settings.extension", { "clock", "timezone", "time zone" }, "날짜 및 시간" },
  { "Sharing", "com.apple.Sharing-Settings.extension", { "computer name", "remote", "file sharing" }, "공유" },
  { "Time Machine", "com.apple.Time-Machine-Settings.extension", { "backup" } },
  { "Appearance", "com.apple.Appearance-Settings.extension", { "dark mode", "light mode", "theme", "accent" }, "화면 모드" },
  { "Accessibility", "com.apple.Accessibility-Settings.extension", { "voiceover", "zoom", "a11y" }, "손쉬운 사용" },
  { "Menu Bar", "com.apple.ControlCenter-Settings.extension", { "control center", "control centre" }, "메뉴 막대" },
  { "Apple Intelligence & Siri", "com.apple.Siri-Settings.extension", { "siri", "assistant" }, "Apple Intelligence 및 Siri" },
  { "Spotlight", "com.apple.Spotlight-Settings.extension", { "search" } },
  { "Privacy & Security", "com.apple.settings.PrivacySecurity.extension", { "permissions", "filevault", "gatekeeper" }, "개인정보 보호 및 보안" },
  { "Privacy & Security › Accessibility", "com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility", { "permissions" }, "손쉬운 사용" },
  { "Privacy & Security › Full Disk Access", "com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles", { "permissions", "files" }, "전체 디스크 접근 권한" },
  { "Privacy & Security › Automation", "com.apple.settings.PrivacySecurity.extension?Privacy_Automation", { "permissions", "applescript" }, "자동화" },
  { "Privacy & Security › Camera", "com.apple.settings.PrivacySecurity.extension?Privacy_Camera", { "permissions", "webcam" }, "카메라" },
  { "Privacy & Security › Microphone", "com.apple.settings.PrivacySecurity.extension?Privacy_Microphone", { "permissions", "mic" }, "마이크" },
  { "Privacy & Security › Screen & System Audio Recording", "com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture", { "screen recording", "screen capture", "permissions" }, "화면 및 시스템 오디오 녹음" },
  { "Desktop & Dock", "com.apple.Desktop-Settings.extension", { "dock", "mission control", "hot corners", "stage manager" }, "데스크탑 및 Dock" },
  { "Displays", "com.apple.Displays-Settings.extension", { "monitor", "screen", "resolution", "brightness", "night shift" }, "디스플레이" },
  { "Wallpaper", "com.apple.Wallpaper-Settings.extension", { "background", "screen saver", "screensaver" }, "배경화면" },
  { "Battery", "com.apple.Battery-Settings.extension", { "power", "energy", "low power" }, "배터리" },
  { "Lock Screen", "com.apple.Lock-Screen-Settings.extension", { "sleep", "login window" }, "잠금 화면" },
  { "Touch ID & Password", "com.apple.Touch-ID-Settings.extension", { "fingerprint" }, "Touch ID 및 암호" },
  { "Users & Groups", "com.apple.Users-Groups-Settings.extension", { "accounts", "guest" }, "사용자 및 그룹" },
  { "AutoFill & Passwords", "com.apple.Passwords-Settings.extension", { "keychain" } },
  { "Internet Accounts", "com.apple.Internet-Accounts-Settings.extension", { "mail", "google", "email" }, "인터넷 계정" },
  { "Keyboard", "com.apple.Keyboard-Settings.extension", { "shortcuts", "input sources", "typing" }, "키보드" },
  { "Trackpad", "com.apple.Trackpad-Settings.extension", { "gestures", "touchpad", "click" }, "트랙패드" },
  { "Printers & Scanners", "com.apple.Print-Scan-Settings.extension", { "fax" }, "프린터 및 스캐너" },
}

return {
  search = function(q, context)
    q = q:lower()
    if #q < 2 then return {} end
    -- `loose` is for the typo (30); a wrong-layout substring (34) and the letters in order (20) list too much.
    -- Each name drops them before the two combine, so a Korean name's 34 cannot hide an English name's 30.
    local function match(name, phrases)
      local score = luacast.match(q, name, phrases, true)
      if score ~= 34 and score ~= 20 then return score end
    end
    local results = {}
    for _, pane in ipairs(panes) do
      local score = match(pane[1], pane[3])
      -- Capped at 49, as the apps extension caps an app's localized name: at an equal score apps list first, so
      -- 암호 lists the Passwords app above Touch ID & Password.
      local korean = pane[4] and match(pane[4])
      korean = korean and math.min(korean, 49)
      if korean and (not score or korean > score) then score = korean end
      if score then
        results[#results + 1] = {
          title = pane[1], subtitle = "System Settings", url = "x-apple.systempreferences:" .. pane[2], score = score,
          primary = "Open in System Settings",
        }
      end
    end
    return luacast.best(results, 5, context.picks)
  end,
}
