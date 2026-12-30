#!/bin/sh
# Redraws packaging/macos/icon.icns: four plugin tiles in the app's own palette on a dark
# rounded square. Only needed when the icon changes. Requires ImageMagick (`magick`).
set -eu
cd "$(dirname "$0")"

TMP=$(mktemp -d)
SET="$TMP/icon.iconset"
mkdir "$SET"

magick -size 1024x1024 xc:none \
    -fill '#23213f' -draw 'roundrectangle 100,100 924,924 185,185' \
    -fill '#a9a1f5' \
    -draw 'roundrectangle 262,262 482,482 48,48' \
    -draw 'roundrectangle 542,262 762,482 48,48' \
    -draw 'roundrectangle 262,542 482,762 48,48' \
    -fill '#5fd38d' -draw 'roundrectangle 542,542 762,762 48,48' \
    "$TMP/icon.png"

for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$TMP/icon.png" --out "$SET/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$TMP/icon.png" --out "$SET/icon_${size}x${size}@2x.png" >/dev/null
done

iconutil -c icns "$SET" -o icon.icns
rm -rf "$TMP"
