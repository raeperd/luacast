#!/bin/sh
# Builds dist/luacast.app and dist/luacast.dmg, versioned from app/Cargo.toml.
# With SIGN_KEYCHAIN set to a keychain holding a Developer ID Application certificate, both are
# signed for notarization; without it they are signed ad hoc, which only this Mac trusts.
set -eu
cd "$(dirname "$0")/.."
sign() {
  if [ -n "${SIGN_KEYCHAIN:-}" ]; then
    codesign --force --timestamp --keychain "$SIGN_KEYCHAIN" --sign "Developer ID Application" "$@"
  else
    codesign --force --sign - "$@"
  fi
}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' app/Cargo.toml | head -n 1)
cargo build --release --manifest-path app/Cargo.toml
app=dist/luacast.app
rm -rf "$app" dist/luacast.dmg
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${CARGO_TARGET_DIR:-app/target}/release/luacast" "$app/Contents/MacOS/"
if [ -d app/extensions ]; then
  cp -R app/extensions "$app/Contents/Resources/extensions"
fi
iconset=$(mktemp -d)/icon.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size app/assets/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) app/assets/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/icon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>dev.luacast.app</string>
  <key>CFBundleName</key><string>luacast</string>
  <key>CFBundleExecutable</key><string>luacast</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>dev.luacast.app</string>
      <key>CFBundleURLSchemes</key><array><string>luacast</string></array>
    </dict>
  </array>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>luacast runs AppleScript for system commands.</string>
</dict>
</plist>
PLIST
# The hardened runtime notarization requires blocks Apple Events unless the app is entitled to them.
sign --options runtime --entitlements app/assets/entitlements.plist "$app"
# The image holds the app beside a link to /Applications, so installing is one drag in one window.
image=$(mktemp -d)
cp -R "$app" "$image/"
ln -s /Applications "$image/Applications"
hdiutil create -volname luacast -srcfolder "$image" -ov -format UDZO dist/luacast.dmg >/dev/null
sign dist/luacast.dmg
du -sh "$app" dist/luacast.dmg
