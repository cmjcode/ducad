#!/usr/bin/env bash
# Buat ulang semua ikon desktop dari `ducad-editor/assets/icon.png`:
# DUCAD.icns (macOS), icon.ico (Windows), dan ukuran mac di asset catalog.
#
# icon.png WAJIB berlatar transparan dengan pelat putih membulat ~80% kanvas
# (grid ikon Apple). Jangan diratakan ke warna gelap, dan jangan memakai logo
# "D" tanpa pelat: macOS 26+ menaruh ikon tanpa pelat di atas pelat buatannya
# sendiri, yang hitam di mode gelap.
#
# Ikon iOS/iPadOS (icon_ipad.png) terpisah dan dirender dari
# `images/logo_ios.svg`: App Store iOS melarang kanal alfa, dan iOS memotong
# sudutnya sendiri, jadi latar WAJIB penuh sampai tepi (tanpa pelat, tanpa
# bingkai gelap).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/ducad-editor"

SRC=assets/icon.png
corner=$(magick "$SRC" -format '%[fx:p{0,0}.a]' info:)
if [ "$corner" != "0" ]; then
    echo "[ERROR] Sudut $SRC tidak transparan (alpha=$corner)" >&2
    exit 1
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
SET="$TMP/DUCAD.iconset"
mkdir "$SET"
for s in 16 32 128 256 512; do
    magick "$SRC" -filter Lanczos -resize "${s}x${s}" "PNG32:$SET/icon_${s}x${s}.png"
    magick "$SRC" -filter Lanczos -resize "$((s * 2))x$((s * 2))" "PNG32:$SET/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$SET" -o assets/DUCAD.icns
magick "$SRC" -define icon:auto-resize=256,128,64,48,32,24,16 assets/icon.ico

rsvg-convert -w 1024 -h 1024 images/logo_ios.svg -o "$TMP/ios.png"
magick "$TMP/ios.png" -background white -alpha remove -alpha off PNG24:assets/icon_ipad.png

cp "$SRC" crates/ducad-app/assets/icon.png
cp assets/DUCAD.icns crates/ducad-app/assets/DUCAD.icns
cp assets/icon_ipad.png crates/ducad-app/assets/icon_ipad.png

make xcode-assets

# Hapus extended attributes (termasuk com.apple.quarantine) dan .DS_Store
xattr -cr assets crates/ducad-app/assets apple/Assets.xcassets 2>/dev/null || true
find apple/Assets.xcassets assets -name ".DS_Store" -delete 2>/dev/null || true
