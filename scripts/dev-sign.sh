#!/bin/sh
# 개발용 인증서로 앱에 서명한다. 사용법: scripts/dev-sign.sh <앱 경로>
# codesign은 검색 목록에 있는 키체인만 보므로, 서명하는 동안만 넣고 끝나면 원래 목록으로 되돌린다.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/.toolchain/signing"
kc="$dir/dev.keychain-db"
app="$1"
hash="$(/usr/bin/openssl x509 -in "$dir/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
before="$(security list-keychains -d user | sed 's/^ *"//; s/"$//')"
restore() {
  # 경로에 공백이 있어도 한 줄을 인자 하나로 넘긴다.
  old_ifs="$IFS"; IFS='
'
  # shellcheck disable=SC2086
  security list-keychains -d user -s $before
  IFS="$old_ifs"
}
trap restore EXIT
trap 'exit 1' INT TERM HUP
old_ifs="$IFS"; IFS='
'
# shellcheck disable=SC2086
security list-keychains -d user -s $before "$kc"
IFS="$old_ifs"
security unlock-keychain -p "$(cat "$dir/keychain-password")" "$kc"
codesign --force --timestamp=none --sign "$hash" "$app"
