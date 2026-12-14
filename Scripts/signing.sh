#!/bin/bash
# Sourced by package_app.sh and test_signing.sh. Never print the keychain list.
matches_identity() {
  /usr/bin/awk -v pin="$1" '
    $1 ~ /^[0-9]+\)$/ && toupper($2) == toupper(pin) &&
      /"(Apple Development|Developer ID Application): / { found = 1 }
    END { exit !found }'
}

signing_identity() {
  local config=$1 pin
  if [[ ! -e "$config" && ! -L "$config" ]]; then
    echo -
    return
  fi
  if [[ ! -f "$config" || -L "$config" ]] || ! pin=$(cat "$config") ||
      [[ ! "$pin" =~ ^[0-9a-fA-F]{40}$ ]]; then
    echo "署名設定には証明書の40桁のフィンガープリントを1件指定してください。" >&2
    return 1
  fi
  if ! /usr/bin/security find-identity -v -p codesigning | matches_identity "$pin"; then
    echo "指定した有効な Apple Development または Developer ID Application 署名がありません。" >&2
    return 1
  fi
  echo "$pin"
}

verify_signer() {
  local app=$1 pin=$2
  local requirement='identifier "com.github.clearether.ce-manannan"'
  if [[ "$pin" != - ]]; then
    requirement+=" and anchor apple generic and certificate leaf = H\"$pin\""
  fi
  /usr/bin/codesign --verify --strict -R="$requirement" "$app"
}

designated_requirement() {
  local dr
  dr=$(/usr/bin/codesign --display -r- "$1" 2>/dev/null | sed -nE 's/^(# )?designated => (.+)$/\2/p') || return 1
  [[ -n "$dr" && "$dr" != *$'\n'* ]] || return 1
  printf '%s\n' "$dr"
}

# Apple TN3127: both versions must satisfy the other version's requirement.
compatible_signatures() {
  local old=$1 new=$2 old_dr new_dr
  old_dr=$(designated_requirement "$old") || return 1
  new_dr=$(designated_requirement "$new") || return 1
  /usr/bin/codesign --verify --strict -R="$old_dr" "$new" &&
    /usr/bin/codesign --verify --strict -R="$new_dr" "$old"
}

is_adhoc() {
  /usr/bin/codesign -dv "$1" 2>&1 | grep -Fx 'Signature=adhoc' >/dev/null
}

check_update() {
  local old=$1 new=$2 pin=$3
  [[ -e "$old" || -L "$old" ]] || return 0
  verify_signer "$old" - || return 1
  if is_adhoc "$old"; then
    if [[ "$pin" != - ]]; then
      echo "アドホック署名からの初回移行です。更新後にブラウザの再許可が必要になる場合があります。" >&2
    elif ! compatible_signatures "$old" "$new" 2>/dev/null; then
      echo "$old と署名が異なります。入れ替えるとアクセス許可が外れる場合があります。" >&2
    fi
    return 0
  fi
  if [[ "$pin" == - ]] || ! compatible_signatures "$old" "$new"; then
    echo "$old の証明書署名を引き継げません。署名設定を確認してください。" >&2
    return 1
  fi
}
