#!/bin/sh
# Builds MyVid in release mode and packs it into dist/MyVid.app.
set -eu
cd "$(dirname "$0")/.."

cargo build --release
# Cargo may be set up to build outside this folder, so ask it where the binary went.
target=$(cargo metadata --format-version 1 --no-deps | plutil -extract target_directory raw -o - -)

app=dist/MyVid.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp macos/Info.plist "$app/Contents/Info.plist"
cp macos/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"
cp "$target/release/myvid" "$app/Contents/MacOS/myvid"
codesign --force --sign - "$app"
echo "Built $PWD/$app"
