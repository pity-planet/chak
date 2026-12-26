#!/bin/sh
# Finder Backspace 실제 시험. 사용법: tests/platform/macos/backspace.sh [결과.json]
# 새로 만든 임시 폴더의 파일 3개만 쓴다. Finder의 '실행 취소'로 휴지통에서 되돌리고, 끝나면 그 폴더만 지운다.
set -eu
# Finder를 앞으로 가져오고 시험 폴더의 파일을 휴지통에 넣는다.
[ "${ALONE:-}" = 1 ] || { echo "맥을 쓰지 않을 때 ALONE=1로 돌리세요." >&2; exit 77; }
cd "$(dirname "$0")/../../.."
out="$PWD/${1:-target/backspace.json}"
app="$PWD/target/test-app/Operating Layer.app"
pgrep -f 'MacOS/operating-layer --demo' >/dev/null && { echo "먼저 실행 중인 Operating Layer를 종료하세요."; exit 1; }
dir="$(mktemp -d "${TMPDIR:-/tmp}/operating-layer-backspace.XXXXXX")"
for i in 1 2 3; do echo "synthetic $i" > "$dir/ol-fixture-$i.txt"; done
rm -f "$out"
open -g -n "$app" --args --demo --backspace-test "$out" "$dir"
i=0; while [ ! -s "$out" ] && [ $i -lt 400 ]; do sleep 0.25; i=$((i+1)); done
# 시험이 연 Finder 창만 닫는다. 이름에 이 시험의 폴더가 들어 있는 창이다.
osascript - "$(basename "$dir")" >/dev/null <<'AS' || true
on run argv
    tell application "Finder"
        repeat with i from (count of Finder windows) to 1 by -1
            if name of Finder window i contains (item 1 of argv) then close Finder window i
        end repeat
    end tell
end run
AS
left="$(ls "$dir" | tr '\n' ' ')"
rm -f "$dir/ol-fixture-1.txt" "$dir/ol-fixture-2.txt" "$dir/ol-fixture-3.txt" "$dir/.DS_Store"
rmdir "$dir" || echo "남은 파일이 있어 폴더를 지우지 않았습니다: $dir"
echo "끝났을 때 폴더 내용: $left"
[ -s "$out" ] || { echo "시간 안에 끝나지 않았습니다."; exit 1; }
