#!/bin/sh
# 이 Mac에서만 쓰는 개발용 자체 서명 인증서를 만든다. 배포용이 아니다.
# 비밀 키와 키체인은 Git에서 제외된 .toolchain/signing 안에만 두고, 로그인 키체인과 신뢰 설정은 바꾸지 않는다.
set -eu
umask 077
cd "$(dirname "$0")/.."
dir="$PWD/.toolchain/signing"
kc="$dir/dev.keychain-db"
[ ! -e "$kc" ] || { echo "이미 있습니다: $kc"; exit 0; }
mkdir -p "$dir"
tmp="$(mktemp -d "$dir/tmp.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
/usr/bin/openssl rand -hex 24 > "$dir/keychain-password"
pw="$(cat "$dir/keychain-password")"
cat > "$tmp/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = Operating Layer Local Development
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
/usr/bin/openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 1825 -config "$tmp/cert.cnf" \
  -keyout "$tmp/key.pem" -out "$dir/cert.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$tmp/key.pem" -in "$dir/cert.pem" -out "$tmp/id.p12" -passout "file:$dir/keychain-password"
security create-keychain -p "$pw" "$kc"
security set-keychain-settings "$kc"
security unlock-keychain -p "$pw" "$kc"
security import "$tmp/id.p12" -k "$kc" -P "$pw" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$pw" "$kc" >/dev/null
echo "만들었습니다: $kc"
