#!/bin/sh
# 배포판을 실행하지 않고 서명과 파일을 확인한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
(cd release && shasum -a 256 -c SHA256SUMS.txt)
mountpoint="$t/mount"
mkdir "$mountpoint"
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mountpoint" release/Operating-Layer-*-macos-arm64.dmg
codesign --verify --strict "$mountpoint/Operating Layer.app"
test -x "$mountpoint/Operating Layer.app/Contents/MacOS/operating-layer"
du -sh "$mountpoint/Operating Layer.app"
