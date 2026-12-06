#!/bin/sh
# Builds native/icon/Sportsline.icns from native/icon/AppIcon-1024.png with macOS's own sips and
# iconutil (16 to 512 at 1x and 2x). With --master, first redraws the master from the mark
# (make-icon.swift). Both outputs are committed; rerun after changing the mark.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
master="$here/AppIcon-1024.png"
if [ "${1:-}" = "--master" ]; then
  swift "$here/make-icon.swift" "$master"
fi
set_dir="$(mktemp -d)/Sportsline.iconset"
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$master" --out "$set_dir/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$master" --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$here/Sportsline.icns"
rm -rf "$(dirname "$set_dir")"
echo "wrote $here/Sportsline.icns"
