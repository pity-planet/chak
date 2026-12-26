#!/bin/sh
# 사용자가 허락한 앱을 Slide Over에 넣은 채 데스크톱을 오간다. 데스크톱이 두 개 이상이어야 한다. 창의 자리와 개수만 본다.
# 예: desk.sh 2 com.apple.iCal com.apple.Safari   OL_THERE=1이면 건너편에 시험용 창을 하나 둔다. 보고 있는 화면이 바뀐다. 이 시험이 켠 앱은 끝나고 끈다.
set -eu
cd "$(dirname "$0")/../../.."
idle() { ioreg -c IOHIDSystem -d 4 | awk -F= '/HIDIdleTime/ {printf "%d", $2/1e9; exit}'; }
i=0; until [ "$(idle)" -ge 40 ]; do sleep 1; i=$((i+1)); [ $i -lt 540 ] || { echo "사용자가 맥을 쓰고 있어 시험하지 않았습니다." >&2; exit 77; }; done
rounds=$1; shift
t="$(mktemp -d "$PWD/target/desk.XXXXXX")"
while ! mkdir target/.screen 2>/dev/null; do sleep 1; done; trap 'rmdir target/.screen' EXIT
is_on() { [ "$(osascript -e "application id \"$1\" is running")" = true ]; }
mine=; for a in "$@"; do is_on "$a" || mine="$mine $a"; done
there=; if [ -n "${OL_THERE:-}" ]; then swiftc -O tests/platform/macos/fixture.swift -o "$t/fixture"; there="$t"; fi
open -g -n ${there:+--env OL_THERE="$there"} --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --desk-test "$t/r.json" "$rounds" "$@"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 900 ]; do sleep 0.4; i=$((i+1)); done
sleep 1
for a in $mine; do osascript -e "tell application id \"$a\" to quit" >/dev/null 2>&1 & done; sleep 2
[ -s "$t/r.json" ] || { echo "끝나지 않았습니다: $t"; exit 1; }
python3 -I - "$t/r.json" <<'PY'
import json, sys, collections
rows = json.load(open(sys.argv[1]))
for r in rows:
    if "put in" in r: print("넣기", r["put in"], r["wrong"] or "됨")
tests = [r for r in rows if "what" in r]
bad = 0
for r in tests:
    if r["what"] == "no window": print("문제", r["app"], "창 없음", r["wrong"]); bad += 1; continue
    out = r["wants out"]
    why = [w for w, on in (
        ("오류 " + str(r["wrong"]), r["wrong"]),
        ("카드가 나와 있지 않음", out and not r["out"]),
        ("카드가 들어가지 않음", not out and r["out"]),
        ("이 데스크톱에 창이 없음", out and not r["here"]),
        ("맨 위가 아님", out and r["here"] and not r["top"]),
        ("엉뚱한 데스크톱으로 감", r["at home"] != r["wants home"]),
        ("넣었는데 키보드를 가지고 있음", not out and r["front"]),
        ("앱 창이 남음 " + str(r["windows"]), not out and r["windows"]),
        ("우리 그림이 남음 " + str(r["own"]), not out and r["own"]),
    ) if on]
    if why: print("문제", r["app"], "|", r["what"], "|", *why, r["lies on"]); bad += 1
for r in rows:
    if "released" in r: print("돌려놓음", r["released"], r["at"], r["lies on"], "처음 데스크톱", rows[0]["home"])
print("문제", bad, "/", len(tests)); sys.exit(bool(bad))
PY
