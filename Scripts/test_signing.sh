#!/bin/bash
# Use disposable Mach-O files. No browser data, keychain writes or TCC changes.
set -euo pipefail
cd "$(dirname "$0")/.."
source Scripts/signing.sh
work=$(mktemp -d "${TMPDIR:-/tmp}/ce-manannan-signing.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/Scripts" "$work/build/ce-manannan.app"
cp Scripts/{package_app,signing}.sh "$work/Scripts/"
cd "$work"

reject() {
  if "$@" >check.log 2>&1; then
    echo "Unexpected success in $1" >&2
    exit 1
  fi
}

[[ "$(signing_identity missing)" == - ]]
for value in '' '-' 'Apple Development' '1234' "\$(touch executed)" '0000000000000000000000000000000000000000'; do
  printf '%s\n' "$value" >pin
  reject signing_identity pin
done
[[ ! -e executed ]]
ln -s missing broken
reject signing_identity broken

# Test both supported certificate types without using a developer's key.
pin=0123456789abcdef0123456789abcdef01234567
for kind in 'Apple Development' 'Developer ID Application' 'Apple Distribution'; do
  printf '  1) %s "%s: Test"\n' "$pin" "$kind" >identities
  if [[ "$kind" == 'Apple Distribution' ]]; then
    reject matches_identity "$pin" <identities
  else
    matches_identity "$pin" <identities
    reject matches_identity 1111111111111111111111111111111111111111 <identities
  fi
done
printf '%s\n%s\n' "$pin" "$pin" >pin
reject signing_identity pin

# A missing configured key must stop the package command before cargo or signing.
printf '%s\n' '0000000000000000000000000000000000000000' >.signing-identity
printf 'previous' >build/ce-manannan.app/marker
reject bash Scripts/package_app.sh
grep -q '指定した有効な' check.log
[[ "$(cat build/ce-manannan.app/marker)" == previous ]]

printf 'int main(void) { return 0; }\n' >main.c
xcrun clang main.c -o first
id=com.example.ce-manannan-test
/usr/bin/codesign -fs - -i "$id" first
printf 'int main(void) { return 1; }\n' >main.c
xcrun clang main.c -o changed
/usr/bin/codesign -fs - -i "$id" changed
compatible_signatures first first
is_adhoc first
reject compatible_signatures first changed
reject compatible_signatures first main.c
reject verify_signer first -
cp first expected_id
/usr/bin/codesign -fs - -i com.github.clearether.ce-manannan expected_id
verify_signer expected_id -
reject verify_signer expected_id "$pin"
reject check_update first expected_id -

# Test-only requirements make the forward check succeed and the reverse fail.
# Production signing always uses codesign's default designated requirement.
cp first broad
/usr/bin/codesign -fs - -i "$id" -r="designated => identifier \"$id\"" broad
/usr/bin/codesign --verify --strict -R="$(designated_requirement broad)" changed
reject compatible_signatures broad changed
reject compatible_signatures changed broad
cp changed compatible
/usr/bin/codesign -fs - -i "$id" -r="designated => identifier \"$id\"" compatible
compatible_signatures broad compatible

# Exercise the update policy on fixtures, without requiring a private key in CI.
(
  verify_signer() { /usr/bin/codesign --verify --strict -R="identifier \"$id\"" "$1"; }
  check_update missing first -
  check_update first changed - 2>warning
  grep -q 'アクセス許可' warning
  check_update first compatible "$pin" 2>warning
  grep -q '初回移行' warning
  is_adhoc() { return 1; }
  reject check_update broad compatible -
  reject check_update broad changed "$pin"
  check_update broad compatible "$pin"
)
echo 'Signing checks passed'
