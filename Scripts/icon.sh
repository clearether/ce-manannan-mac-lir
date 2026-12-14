#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/icons
iconset="$out/AppIcon.iconset"
mkdir -p "$iconset"
work=$(mktemp -d "$out/.verify.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
for points in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=''
    if [[ "$scale" == 2 ]]; then suffix='@2x'; fi
    pixels=$((points * scale))
    sips -z "$pixels" "$pixels" Resources/AppIcon.png --out "$iconset/icon_${points}x${points}${suffix}.png" >/dev/null
  done
done
if ! /usr/bin/iconutil -c icns "$iconset" -o "$work/AppIcon.icns" 2>"$out/iconutil.log"; then
  cat "$out/iconutil.log" >&2
  echo 'iconutil で ICNS を生成できなかったため、パッケージ作成を中止します。' >&2
  exit 1
fi
# Rendering the largest image at a smaller size can hide corrupt 16/32px icons.
/usr/bin/iconutil -c iconset "$work/AppIcon.icns" -o "$work/decoded.iconset"
xcrun swift Scripts/verify_icon.swift "$iconset" "$work/decoded.iconset"
sips -z 192 192 Resources/AppIcon.png --out "$work/Mark.png" >/dev/null
mv "$work/AppIcon.icns" "$work/Mark.png" "$out/"
