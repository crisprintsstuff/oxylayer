#!/usr/bin/env bash
set -euo pipefail

version=${1:?pass the workspace version}
numeric=${version%%-*}
bundle="dist/macos/OxyLayer.app"
mkdir -p "$bundle/Contents/MacOS"

executable="$bundle/Contents/MacOS/OxyLayer"
lipo -create \
  target/aarch64-apple-darwin/dist/oxylayer-app \
  target/x86_64-apple-darwin/dist/oxylayer-app \
  -output "$executable"
lipo -verify_arch arm64 x86_64 "$executable"
cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
  <dict>
    <key>CFBundleExecutable</key>
    <string>OxyLayer</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.crisprintsstuff.OxyLayer</string>
    <key>CFBundleName</key>
    <string>OxyLayer</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$numeric</string>
    <key>CFBundleVersion</key>
    <string>$numeric</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
  </dict>
</plist>
PLIST
mkdir -p "$bundle/Contents/Resources"
cp README.md LICENSE-MIT LICENSE-APACHE "$bundle/Contents/Resources/"
plutil -lint "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
test "$("$executable" --version)" = "OxyLayer $version"
ln -sfn /Applications dist/macos/Applications
hdiutil create -ov -volname OxyLayer -srcfolder dist/macos -format UDZO \
  "dist/OxyLayer-$version-macos-universal.dmg"
