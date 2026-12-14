#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
source Scripts/signing.sh
identity=$(signing_identity .signing-identity)
if [[ "$identity" == - ]]; then
  echo '証明書の指定がないため、検証用のアドホック署名を使います。' >&2
fi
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
# Sign a fresh bundle. Failed signing or compatibility checks leave the last
# known good package untouched, including when the keychain is unavailable.
if [[ -L "$(dirname "$app")" || -L "$app" || ( -e "$app" && ! -d "$app" ) ]]; then
  echo "出力先を確認してください。$app" >&2
  exit 1
fi
work=$(mktemp -d build/.package.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
candidate="$work/ce-manannan.app"
contents="$candidate/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 target/release/ce-manannan "$contents/MacOS/ce-manannan"
cp Resources/Info.plist "$contents/"
cp build/icons/{AppIcon.icns,Mark.png} "$contents/Resources/"
plutil -lint "$contents/Info.plist"
/usr/bin/codesign --force --sign "$identity" --timestamp=none "$candidate"
verify_signer "$candidate" "$identity"
check_update /Applications/ce-manannan.app "$candidate" "$identity"
check_update "$app" "$candidate" "$identity"
mkdir -p "$(dirname "$app")"
/usr/bin/ditto "$candidate" "$app"
verify_signer "$app" "$identity"
file "$app/Contents/MacOS/ce-manannan"
du -sh "$app"
