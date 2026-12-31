#!/usr/bin/env bash
# Builds target/Zooslick.app, signed for this Mac only, and registers it for zulip:// links, so
# that single sign-on can return from the browser. Not for release.
set -euo pipefail
cd "$(dirname "$0")/.."

app=target/Zooslick.app
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

cargo build --locked --release -p zooslick-desktop
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/zooslick-desktop "$app/Contents/MacOS/"
cp apps/desktop/assets/app-icon/icon.icns "$app/Contents/Resources/"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>com.zooslick.app</string>
    <key>CFBundleName</key>
    <string>Zooslick</string>
    <key>CFBundleExecutable</key>
    <string>zooslick-desktop</string>
    <key>CFBundleIconFile</key>
    <string>icon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>com.zooslick.app</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>zulip</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"
codesign --force --sign - "$app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
echo "build-macos: $app"
