#!/bin/sh
# 화면 위쪽을 한 번 더 밀기와 오른쪽 길게 누르기를 마우스와 같은 신호로 시험한다. 약 12초 동안 포인터를 움직이므로
# 40초 동안 아무 입력이 없을 때만 시작한다. 다른 앱에는 클릭이 가지 않는다.
set -eu
cd "$(dirname "$0")/../../.."
idle() { ioreg -c IOHIDSystem -d 4 | awk '/HIDIdleTime/ { printf "%d", $NF / 1000000000; exit }'; }
i=0; while [ "$(idle)" -lt 40 ]; do i=$((i+1)); [ $i -gt 260 ] && { echo '컴퓨터를 쓰는 중이라 시험하지 않았습니다.'; exit 77; }; sleep 2; done
t="$(mktemp -d "$PWD/target/pointer.XXXXXX")"
# 셸에서 바로 켜면 권한이 셸의 것으로 계산된다.
open -g -n --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --pointer-test "$t/r.json"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 120 ]; do sleep 0.3; i=$((i+1)); done
cat "$t/err.txt"
grep -q '"failed":\[\]' "$t/r.json"
