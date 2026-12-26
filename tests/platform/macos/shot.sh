#!/bin/sh
# 스크린샷: 이 앱의 창 일부를 찍어, 조각이 떨어져 나와 카드가 되고 돌아가는 움직임을 본다. 사용자의 클립보드는 건드리지 않는다.
# 예: shot.sh        8배 느리게
#     shot.sh 1      제 속도로
set -eu
cd "$(dirname "$0")/../../.."
t="$(mktemp -d "$PWD/target/shot.XXXXXX")"; mkdir "$t/kept"
while ! mkdir target/.screen 2>/dev/null; do sleep 1; done; trap 'rmdir target/.screen' EXIT
open -g -n ${OL_TEST_LOCKED:+--env OL_TEST_LOCKED=1} --env OL_TEST_CLIPBOARD=1 --env OL_TEST_FOLDER="$t/kept" --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --shot-test "$t" "${1:-0.12}"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 200 ]; do sleep 0.3; i=$((i+1)); done
cat "$t/r.json" "$t/err.txt"; echo "$t"
