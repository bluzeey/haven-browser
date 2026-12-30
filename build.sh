#!/bin/zsh
# Builds dist/Haven.app. "./build.sh test" builds a separate copy for automated checks.
# "./build.sh install" also closes Haven, puts the new one in /Applications and opens it again.
# A running app is never written to: macOS kills an app whose file changes under it.
set -e
cd "${0:A:h}"
if [[ "$1" == test ]]; then NAME="Haven Test"; ID=app.haven.browser.test; FLAGS=(--features selftest --target-dir target/test); BIN=target/test/release/haven
else NAME="Haven"; ID=app.haven.browser; FLAGS=(); BIN=target/release/haven; fi
cargo build --release $FLAGS 2>&1 | grep -E '^error|warning: unused|Finished' -A6
FINAL="dist/$NAME.app"; APP="dist/new/$NAME.app"; rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/haven"
if [[ ! -f dist/icon.icns ]]; then
  I=dist/icon.iconset; mkdir -p $I
  sips -s format png ui/icon.svg --out dist/icon.png >/dev/null
  for s in 16 32 128 256 512; do sips -z $s $s dist/icon.png --out $I/icon_${s}x${s}.png >/dev/null; sips -z $((s*2)) $((s*2)) dist/icon.png --out $I/icon_${s}x${s}@2x.png >/dev/null; done
  iconutil -c icns $I -o dist/icon.icns
fi
cp dist/icon.icns "$APP/Contents/Resources/icon.icns"
cat > "$APP/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict>
<key>CFBundleName</key><string>$NAME</string><key>CFBundleDisplayName</key><string>$NAME</string><key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleExecutable</key><string>haven</string><key>CFBundleIconFile</key><string>icon</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string><key>CFBundleVersion</key><string>1</string><key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/><key>NSPrincipalClass</key><string>NSApplication</string>
<key>NSCameraUsageDescription</key><string>A website you opened wants to use the camera.</string><key>NSMicrophoneUsageDescription</key><string>A website you opened wants to use the microphone.</string>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoadsInWebContent</key><true/></dict>
<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>Web address</string><key>CFBundleURLSchemes</key><array><string>http</string><string>https</string></array></dict></array>
</dict></plist>
P
codesign --force -s - --options runtime --entitlements ui/entitlements.plist "$APP" 2>&1
swap() { # new copy, place: the old one is moved aside whole, so its files never change
  local old="dist/old-$(date +%s)"; [[ -e "$2" ]] && mv "$2" "$old"; mv "$1" "$2"; rm -rf "$old"
}
swap "$APP" "$FINAL"; du -sh "$FINAL"
if [[ "$1" == install ]]; then
  osascript -e 'if application id "app.haven.browser" is running then tell application id "app.haven.browser" to quit' >/dev/null
  for i in {1..50}; do pgrep -f 'Haven.app/Contents/MacOS/haven' >/dev/null || break; sleep 0.2; done
  pgrep -f 'Haven.app/Contents/MacOS/haven' >/dev/null && { echo "Haven is still open; not replaced"; exit 1 }
  ditto "$FINAL" "dist/new/Haven.app"; swap "dist/new/Haven.app" /Applications/Haven.app
  codesign --verify /Applications/Haven.app && open /Applications/Haven.app && echo "installed and opened"
fi
