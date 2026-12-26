#!/bin/sh
# 외장 드라이브에서의 Finder Backspace 시험. 20MB짜리 시험용 디스크 이미지를 만들어 붙이고, 그 안의 파일 3개로 같은 시험을 한다.
set -eu
# Finder를 앞으로 가져오고 시험 폴더의 파일을 휴지통에 넣는다.
[ "${ALONE:-}" = 1 ] || { echo "맥을 쓰지 않을 때 ALONE=1로 돌리세요." >&2; exit 77; }
cd "$(dirname "$0")/../../.."
r="$(mktemp -d "$PWD/target/volume.XXXXXX")"
hdiutil create -quiet -size 20m -fs HFS+ -volname "OL Test" "$r/disk.dmg"
v="$(hdiutil attach -nobrowse "$r/disk.dmg" | sed -n 's|.*\(/Volumes/.*\)|\1|p' | tail -1)"
trap 'sleep 1; hdiutil detach -quiet "$v" || hdiutil detach -quiet -force "$v"' EXIT
echo "디스크: $v"
TMPDIR="$v" tests/platform/macos/backspace.sh target/backspace-volume.json
