#!/bin/sh
# Turns AppIcon.svg into AppIcon.icns.
set -eu
cd "$(dirname "$0")"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/AppIcon.iconset"

# No 16 and 32 pixel images: macOS puts a grey box around those, but not around the bigger ones
# when it scales them down itself.
for size in 128 256 512; do
  double=$((size * 2))
  sips -s format png -z $size $size AppIcon.svg \
    --out "$work/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
  sips -s format png -z $double $double AppIcon.svg \
    --out "$work/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$work/AppIcon.iconset" -o AppIcon.icns
echo "Built $PWD/AppIcon.icns"
