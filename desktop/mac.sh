#!/bin/bash
# wraps the window program into something macs treat as an app. usage: mac.sh program new.app
# install.sh and the releases both use it. has to run on bash 3.2
set -e
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' desktop/Cargo.toml | head -1)
rm -rf "$2"; mkdir -p "$2/Contents/MacOS" "$2/Contents/Resources"; cp "$1" "$2/Contents/MacOS/unmeta-app"
cat >"$2/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.vqol.unmeta</string>
<key>CFBundleName</key><string>unmeta</string>
<key>CFBundleExecutable</key><string>unmeta-app</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
# only looks, so it's fine when this doesn't work
set="$2.iconset"; mkdir -p "$set"
for s in 16 32 128 256; do
    sips -z $s $s android/res/drawable-nodpi/mark.png --out "$set/icon_${s}x$s.png" || true
    sips -z $((s * 2)) $((s * 2)) android/res/drawable-nodpi/mark.png --out "$set/icon_${s}x$s@2x.png" || true
done >/dev/null 2>&1
iconutil -c icns "$set" -o "$2/Contents/Resources/icon.icns" >/dev/null 2>&1 || true
rm -rf "$set"
