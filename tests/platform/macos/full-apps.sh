#!/bin/sh
# 사용자가 허락한 앱 하나를 전체 화면으로 만들고 나머지를 그 위에서 Slide Over에 넣고 뺀다. 창의 자리와 개수만 본다.
# 예: full-apps.sh 2 com.apple.Safari com.apple.iCal com.apple.MobileSMS   이 시험이 켠 앱은 끝나고 끈다.
set -eu
cd "$(dirname "$0")/../../.."
idle() { ioreg -c IOHIDSystem -d 4 | awk -F= '/HIDIdleTime/ {printf "%d", $2/1e9; exit}'; }
i=0; until [ "$(idle)" -ge 40 ]; do sleep 1; i=$((i+1)); [ $i -lt 540 ] || { echo "사용자가 맥을 쓰고 있어 시험하지 않았습니다." >&2; exit 77; }; done
rounds=$1; host=$2; shift 2
t="$(mktemp -d "$PWD/target/full-apps.XXXXXX")"
while ! mkdir target/.screen 2>/dev/null; do sleep 1; done; trap 'rmdir target/.screen' EXIT
is_on() { [ "$(osascript -e "application id \"$1\" is running")" = true ]; }
mine=; for a in "$host" "$@"; do is_on "$a" || mine="$mine $a"; done
open -b "$host"; sleep 4
open -g -n --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --full-test "$t/r.json" "$rounds" "$host" - "$@"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 1500 ]; do sleep 0.4; i=$((i+1)); done
sleep 1
for a in $mine; do osascript -e "tell application id \"$a\" to quit" >/dev/null 2>&1 & done; sleep 2
[ -s "$t/r.json" ] || { echo "끝나지 않았습니다: $t"; exit 1; }
echo "$t"
python3 -I tests/platform/macos/full-check.py "$t/r.json"
