#!/bin/sh
# 모든 화면이 테두리에서 흘러나오고 돌아가는 움직임을 느리게 해서 찍는다. 이 앱의 창만 찍히고 키보드와 포인터는 건드리지 않는다.
# 예: flow.sh                    모두, 10배 느리게
#     flow.sh side,settings 1    고른 것만, 제 속도로
#     이름: side palette dial slider ring card settings shelf memo calc clock
set -eu
cd "$(dirname "$0")/../../.."
t="$(mktemp -d "$PWD/target/flow.XXXXXX")"
open -g -n ${OL_TEST_LOCKED:+--env OL_TEST_LOCKED=1} --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --flow-test "$t" "${1:-all}" "${2:-0.1}"
i=0; while [ ! -s "$t/done" ] && [ $i -lt 1500 ]; do sleep 0.3; i=$((i+1)); done
cat "$t/err.txt"; echo "$t"
