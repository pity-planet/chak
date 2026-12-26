#!/bin/sh
# 사용자가 허락한 앱을 Slide Over에 여러 번 넣었다 빼고, 그때마다 화면에 남은 창이 없는지 본다. 창의 자리와 개수만 본다.
# 예: ghost-apps.sh 3 com.apple.iCal com.apple.Safari   이 시험이 켠 앱은 끝나고 끈다.
set -eu
cd "$(dirname "$0")/../../.."
idle() { ioreg -c IOHIDSystem -d 4 | awk -F= '/HIDIdleTime/ {printf "%d", $2/1e9; exit}'; }
i=0; until [ "$(idle)" -ge 40 ]; do sleep 1; i=$((i+1)); [ $i -lt 540 ] || { echo "사용자가 맥을 쓰고 있어 시험하지 않았습니다." >&2; exit 77; }; done
rounds=$1; shift
t="$(mktemp -d "$PWD/target/ghost-apps.XXXXXX")"
while ! mkdir target/.screen 2>/dev/null; do sleep 1; done; trap 'rmdir target/.screen' EXIT
is_on() { [ "$(osascript -e "application id \"$1\" is running")" = true ]; }
mine=; for a in "$@"; do is_on "$a" || mine="$mine $a"; done
open -g -n --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --ghost-apps "$t/r.json" "$rounds" "$@"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 900 ]; do sleep 0.4; i=$((i+1)); done
sleep 1
for a in $mine; do osascript -e "tell application id \"$a\" to quit" >/dev/null 2>&1 & done; sleep 2
[ -s "$t/r.json" ] || { echo "끝나지 않았습니다: $t"; exit 1; }
python3 -I - "$t/r.json" <<'PY'
import json, sys, collections
rows = json.load(open(sys.argv[1]))
for r in rows:
    if "put in" in r: print("넣기", r["put in"], r["wrong"] or "됨")
tests = [r for r in rows if "app" in r]
bad = []
for r in tests:
    why = [w for w, on in (("안 나옴", not r["came"]), ("안 들어감", r["still out"]), ("오류 " + str(r["wrong"]), r["wrong"]), ("우리 그림이 남음 " + str(r["own"]), r["own"]), ("앱 창이 남음 " + str(r["left"]), r["left"])) if on]
    if why: bad.append((r["app"], r["round"], r["stay"], why))
print("횟수", dict(collections.Counter(r["app"] for r in tests)))
for b in bad: print("문제", *b)
print("처음 자리", rows[0]["before"]); print("끝난 자리", rows[-1]["after"])
print("문제", len(bad), "/", len(tests)); sys.exit(bool(bad))
PY
