#!/bin/bash
set -euo pipefail
app=$1
binary=$2
version=$3
id=$4
feed=$5
contents="$app/Contents"
mkdir "$app"
mkdir -p "$contents"/{Frameworks,MacOS,Resources}
ditto "$SPARKLE_DIR/Sparkle.framework" "$contents/Frameworks/Sparkle.framework"
cp "$SPARKLE_DIR/LICENSE" "$contents/Resources/Sparkle-LICENSE"
cp docs/gpui-LICENSE-APACHE "$contents/Resources/"
cp "$binary" "$contents/MacOS/alloc-tilt"
otool -L "$binary" | grep -F '@rpath/Sparkle.framework/'
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>alloc-tilt</string>
<key>CFBundleName</key><string>Alloc Tilt</string>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>15.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>SUFeedURL</key><string>$feed</string>
<key>SUPublicEDKey</key><string>${SPARKLE_PUBLIC_KEY:?}</string>
<key>SUVerifyUpdateBeforeExtraction</key><true/>
<key>SURequireSignedFeed</key><true/>
<key>SURequireFeedBundleIdentifier</key><true/>
<key>SUSignedFeedFailureExpirationInterval</key><integer>0</integer>
<key>SUEnableAutomaticChecks</key><true/>
<key>SUAllowsAutomaticUpdates</key><false/>
<key>SUEnableSystemProfiling</key><false/>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
