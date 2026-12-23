#!/bin/bash
# Собирает dist/IPA Desk.app
set -euo pipefail
cd "$(dirname "$0")/.."
# Без этого в программу попадают пути сборки с именем пользователя.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
cargo build --release
packaging/build-tools.sh
rm -rf "dist/IPA Desk.app"
app="dist/IPA Desk.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cp packaging/AppIcon.icns "$app/Resources/AppIcon.icns"
cp target/release/ipadesk "$app/MacOS/ipadesk"
mkdir -p "$app/Helpers"
cp -R target/tools/bin target/tools/lib "$app/Helpers/"
cp -R target/tools/licenses "$app/Resources/Licenses"
cat > "$app/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ipadesk</string>
<key>CFBundleIdentifier</key><string>local.ipadesk</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundleName</key><string>IPA Desk</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.3.0</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign --force --sign - "dist/IPA Desk.app"
echo "Готово: $PWD/dist/IPA Desk.app"
