#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
export CARGO_TARGET_DIR="$PWD/target"
if xcrun --sdk macosx metal --version >/dev/null 2>&1; then
  cargo build --release --locked --no-default-features
else
  cargo build --release --locked
fi
Scripts/icon.sh
app=build/ce-manannan.app
if [[ -L "$app" || ( -e "$app" && ! -d "$app" ) ]]; then
  # Finder can leave an alias behind after moving the app to Applications.
  app=build/package/ce-manannan.app
fi
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 target/release/ce-manannan "$contents/MacOS/ce-manannan"
cp Resources/Info.plist "$contents/"
cp build/icons/{AppIcon.icns,Mark.png} "$contents/Resources/"
plutil -lint "$contents/Info.plist"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"
file "$contents/MacOS/ce-manannan"
du -sh "$app"
