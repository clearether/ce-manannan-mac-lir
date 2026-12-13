#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/icons
iconset="$out/AppIcon.iconset"
mkdir -p "$iconset"
for points in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=''
    if [[ "$scale" == 2 ]]; then suffix='@2x'; fi
    pixels=$((points * scale))
    sips -z "$pixels" "$pixels" Resources/AppIcon.png --out "$iconset/icon_${points}x${points}${suffix}.png" >/dev/null
  done
done
if ! iconutil --convert icns "$iconset" --output "$out/AppIcon.icns" 2>"$out/iconutil.log"; then
  # Some headless CLT installations fail to encode iconsets. Pack the same PNGs.
  /usr/bin/perl -e '
    use strict;
    use warnings;
    local $/;
    my $bytes = "";
    my @types = qw(icp4 ic11 icp5 ic12 ic07 ic13 ic08 ic14 ic09 ic10);
    for my $n (16, 32, 128, 256, 512) {
      for my $suffix ("", "\@2x") {
        open my $file, "<:raw", "$ARGV[0]/icon_${n}x${n}$suffix.png" or die $!;
        my $png = <$file>;
        die "invalid PNG" unless substr($png,0,4) eq "\x89PNG";
        $bytes .= pack("a4N", shift @types, length($png)+8) . $png;
      }
    }
    print pack("a4N", "icns", length($bytes)+8), $bytes;
  ' "$iconset" > "$out/AppIcon.icns"
fi
sips -g pixelWidth "$out/AppIcon.icns" | grep -q 'pixelWidth: 1024'
sips -z 192 192 Resources/AppIcon.png --out "$out/Mark.png" >/dev/null
