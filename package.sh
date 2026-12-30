#!/bin/sh
set -eu
cd "$(dirname "$0")"

app=target/Naviwave.app
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"

cargo build --release
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/naviwave "$app/Contents/MacOS/naviwave"
xcrun actool "$PWD/assets/Naviwave.icon" --compile "$PWD/$app/Contents/Resources" \
    --app-icon Naviwave --platform macosx --minimum-deployment-target 12.0 \
    --output-partial-info-plist "$PWD/target/icon.plist" >/dev/null

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>naviwave</string>
    <key>CFBundleIdentifier</key><string>dev.edfloreshz.naviwave</string>
    <key>CFBundleName</key><string>Naviwave</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleIconFile</key><string>Naviwave</string>
    <key>CFBundleIconName</key><string>Naviwave</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key><string>Naviwave plays music from servers on your network.</string>
</dict>
</plist>
EOF

codesign --force --sign - "$app"
echo "$app"
