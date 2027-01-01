#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked
app="target/Alloc Tilt.app"
mkdir -p "$app/Contents/MacOS"
cp target/debug/alloc-tilt "$app/Contents/MacOS/alloc-tilt.new"
mv "$app/Contents/MacOS/alloc-tilt.new" "$app/Contents/MacOS/alloc-tilt"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>alloc-tilt</string>
<key>CFBundleName</key><string>Alloc Tilt</string>
<key>CFBundleIdentifier</key><string>com.tanaka-takuto.alloc-tilt</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
