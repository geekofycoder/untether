#!/bin/sh
# Makes dist/Untether.app: the app with scrcpy's official Mac build inside (tools/scrcpy, unpacked from its GitHub release after checking SHA256SUMS.txt).
set -e
cd "$(dirname "$0")"
cargo build --release
A=dist/Untether.app/Contents
rm -rf dist/Untether.app
mkdir -p $A/MacOS $A/Resources
cp target/release/untether $A/MacOS/Untether
cp -R tools/scrcpy $A/Resources/scrcpy
cp NOTICE.md $A/Resources/
cat > $A/Info.plist <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Untether</string><key>CFBundleExecutable</key><string>Untether</string>
<key>CFBundleIdentifier</key><string>io.github.geekofycoder.untether</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.2.0</string><key>LSMinimumSystemVersion</key><string>12.0</string><key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Untether connects to your phone on this network.</string>
<key>NSBonjourServices</key><array><string>_adb-tls-connect._tcp</string><string>_adb-tls-pairing._tcp</string></array>
</dict></plist>
P
codesign --force --deep -s - dist/Untether.app
du -sh dist/Untether.app
