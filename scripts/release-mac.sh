#!/bin/sh
# macOS 설치 파일(dmg)을 만든다. 결과는 release/ 아래. 공증은 하지 않는다(Apple 개발자 계정 필요).
set -eu
cd "$(dirname "$0")/.."
. scripts/env.sh
unset CARGO_TARGET_DIR
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/chak --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
v="$(python3 -I -c 'import json;print(json.load(open("apps/desktop-host/tauri.conf.json"))["version"])')"
(cd apps/desktop-host && ../desktop-ui/node_modules/.bin/tauri build --bundles app)
app="target/release/bundle/macos/Operating Layer.app"
mkdir -p release
python3 -I scripts/licenses.py release/THIRD_PARTY_LICENSES.txt aarch64-apple-darwin
cp release/THIRD_PARTY_LICENSES.txt LICENSE "$app/Contents/Resources/"
# 시험용 코드가 섞여 나가지 않았는지 본다.
if strings -a "$app/Contents/MacOS/operating-layer" | grep -q -e '--operator-test' -e '--over-test'; then echo "시험 코드가 들어 있습니다."; exit 1; fi
if [ -e .toolchain/signing/dev.keychain-db ]; then scripts/dev-sign.sh "$app"; else codesign --force --sign - "$app"; fi
codesign --verify --strict "$app"
python3 -I - "$app/Contents/MacOS/operating-layer" "$HOME" <<'PYTHON'
import os, sys
with open(sys.argv[1], "rb") as binary:
    if os.fsencode(sys.argv[2]) in binary.read():
        sys.exit("실행 파일에 홈 폴더 경로가 남아 있습니다.")
PYTHON
room="$(mktemp -d "$PWD/target/dmg.XXXXXX")"
cp -R "$app" "$room/"
ln -s /Applications "$room/Applications"
cp docs/INSTALL.md "$room/설치 안내.md"
dmg="release/Chak-$v-macos-arm64.dmg"
hdiutil create -quiet -ov -volname "Operating Layer $v" -srcfolder "$room" -format UDZO "$dmg"
hdiutil verify -quiet "$dmg"
(cd release && shasum -a 256 ./*.dmg THIRD_PARTY_LICENSES.txt > SHA256SUMS.txt && cat SHA256SUMS.txt)
ls -la release
