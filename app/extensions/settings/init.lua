-- System Settings panes: { name, URL id, extra search words }. Every URL was checked on macOS 26.
local panes = {
  { "Wi-Fi", "com.apple.wifi-settings-extension", { "wifi", "wireless", "internet" } },
  { "Bluetooth", "com.apple.BluetoothSettings", { "headphones", "airpods" } },
  { "Network", "com.apple.Network-Settings.extension", { "ethernet", "proxy", "dns", "internet" } },
  { "VPN", "com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension", { "tunnel" } },
  { "Notifications", "com.apple.Notifications-Settings.extension", { "alerts", "banners" } },
  { "Sound", "com.apple.Sound-Settings.extension", { "audio", "volume", "speaker", "output", "input" } },
  { "Focus", "com.apple.Focus-Settings.extension", { "do not disturb", "dnd" } },
  { "Screen Time", "com.apple.Screen-Time-Settings.extension", { "parental", "limits" } },
  { "General", "com.apple.systempreferences.GeneralSettings", { "preferences", "settings" } },
  { "About", "com.apple.SystemProfiler.AboutExtension", { "serial", "version", "this mac" } },
  { "Software Update", "com.apple.Software-Update-Settings.extension", { "upgrade", "macos" } },
  { "Storage", "com.apple.settings.Storage", { "disk", "space" } },
  { "AirDrop & Continuity", "com.apple.AirDrop-Handoff-Settings.extension", { "handoff", "airplay" } },
  { "Login Items & Extensions", "com.apple.LoginItems-Settings.extension", { "startup", "autostart", "launch" } },
  { "Language & Region", "com.apple.Localization-Settings.extension", { "locale", "country" } },
  { "Date & Time", "com.apple.Date-Time-Settings.extension", { "clock", "timezone", "time zone" } },
  { "Sharing", "com.apple.Sharing-Settings.extension", { "computer name", "remote", "file sharing" } },
  { "Time Machine", "com.apple.Time-Machine-Settings.extension", { "backup" } },
  { "Appearance", "com.apple.Appearance-Settings.extension", { "dark mode", "light mode", "theme", "accent" } },
  { "Accessibility", "com.apple.Accessibility-Settings.extension", { "voiceover", "zoom", "a11y" } },
  { "Menu Bar", "com.apple.ControlCenter-Settings.extension", { "control center", "control centre" } },
  { "Apple Intelligence & Siri", "com.apple.Siri-Settings.extension", { "siri", "assistant" } },
  { "Spotlight", "com.apple.Spotlight-Settings.extension", { "search" } },
  { "Privacy & Security", "com.apple.settings.PrivacySecurity.extension", { "permissions", "filevault", "gatekeeper" } },
  { "Privacy & Security › Accessibility", "com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility", { "permissions" } },
  { "Privacy & Security › Full Disk Access", "com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles", { "permissions", "files" } },
  { "Privacy & Security › Automation", "com.apple.settings.PrivacySecurity.extension?Privacy_Automation", { "permissions", "applescript" } },
  { "Privacy & Security › Camera", "com.apple.settings.PrivacySecurity.extension?Privacy_Camera", { "permissions", "webcam" } },
  { "Privacy & Security › Microphone", "com.apple.settings.PrivacySecurity.extension?Privacy_Microphone", { "permissions", "mic" } },
  { "Privacy & Security › Screen & System Audio Recording", "com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture", { "screen recording", "screen capture", "permissions" } },
  { "Desktop & Dock", "com.apple.Desktop-Settings.extension", { "dock", "mission control", "hot corners", "stage manager" } },
  { "Displays", "com.apple.Displays-Settings.extension", { "monitor", "screen", "resolution", "brightness", "night shift" } },
  { "Wallpaper", "com.apple.Wallpaper-Settings.extension", { "background", "screen saver", "screensaver" } },
  { "Battery", "com.apple.Battery-Settings.extension", { "power", "energy", "low power" } },
  { "Lock Screen", "com.apple.Lock-Screen-Settings.extension", { "sleep", "login window" } },
  { "Touch ID & Password", "com.apple.Touch-ID-Settings.extension", { "fingerprint" } },
  { "Users & Groups", "com.apple.Users-Groups-Settings.extension", { "accounts", "guest" } },
  { "AutoFill & Passwords", "com.apple.Passwords-Settings.extension", { "keychain" } },
  { "Internet Accounts", "com.apple.Internet-Accounts-Settings.extension", { "mail", "google", "email" } },
  { "Keyboard", "com.apple.Keyboard-Settings.extension", { "shortcuts", "input sources", "typing" } },
  { "Trackpad", "com.apple.Trackpad-Settings.extension", { "gestures", "touchpad", "click" } },
  { "Printers & Scanners", "com.apple.Print-Scan-Settings.extension", { "fax" } },
}

return {
  search = function(q)
    q = q:lower()
    if #q < 2 then return {} end
    local results = {}
    for _, pane in ipairs(panes) do
      -- `loose` is for the typo (30); a wrong-layout substring (34) and the letters in order (20) list too much.
      local score = luacast.match(q, pane[1], pane[3], true)
      if score and score ~= 34 and score ~= 20 then
        results[#results + 1] = {
          title = pane[1], subtitle = "System Settings", url = "x-apple.systempreferences:" .. pane[2], score = score,
        }
      end
    end
    return luacast.best(results, 5)
  end,
}
