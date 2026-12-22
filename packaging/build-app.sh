#!/bin/bash
# Собирает dist/IPA Desk.app
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
app="dist/IPA Desk.app/Contents"
mkdir -p "$app/MacOS"
cp target/release/ipadesk "$app/MacOS/ipadesk"
cat > "$app/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ipadesk</string>
<key>CFBundleIdentifier</key><string>local.ipadesk</string>
<key>CFBundleName</key><string>IPA Desk</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign --force --sign - "dist/IPA Desk.app"
echo "Готово: $PWD/dist/IPA Desk.app"
