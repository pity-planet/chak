#!/bin/sh
# 사용자가 고른 앱을 Slide Over에 넣고, 넘기고, 밀어 넣고, 불러내고, 전체 화면에서도 넣어 본 뒤 제자리로 돌려놓는다.
# 창의 자리와 상태만 본다. 내용은 읽거나 찍지 않고 키보드와 포인터도 건드리지 않는다.
# 예: over-look.sh com.apple.iCal com.apple.Safari
set -eu
cd "$(dirname "$0")/../../.."
out="$PWD/target/over-look.json"; rm -f "$out" target/over-look.err
# Slide Over의 창은 앞으로 나와 키보드를 받는다. 사용자가 손을 멈춘 뒤에 시작한다.
idle() { ioreg -c IOHIDSystem -d 4 | awk -F= '/HIDIdleTime/ {printf "%d", $2/1e9; exit}'; }
# 데스크톱을 넘기는 시험(OL_DESKTOPS=1)은 보고 있는 화면이 바뀌므로 더 오래 기다린다.
need=12; [ -z "${OL_DESKTOPS:-}" ] || need=40
i=0; until [ "$(idle)" -ge "$need" ]; do sleep 1; i=$((i+1)); [ $i -lt 540 ] || { echo "사용자가 맥을 쓰고 있어 시험하지 않았습니다." >&2; exit 77; }; done
while ! mkdir target/.screen 2>/dev/null; do sleep 1; done; trap 'rmdir target/.screen' EXIT
open -g -n ${OL_TEST_LOCKED:+--env OL_TEST_LOCKED=1} ${OL_FILM:+--env OL_FILM="$OL_FILM"} ${OL_DESKTOPS:+--env OL_DESKTOPS=1} ${OL_HANDS:+--env OL_HANDS=1} --stderr target/over-look.err "target/test-app/Operating Layer.app" --args --demo --over-look "$out" "$@"
i=0; while [ ! -s "$out" ] && [ $i -lt 240 ]; do sleep 0.3; i=$((i+1)); done
cat "$out" target/over-look.err
