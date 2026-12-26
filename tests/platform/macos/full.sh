#!/bin/sh
# ALONE=1 필요. 한 시험 창이 전체 화면일 때 다른 시험 창을 Slide Over에 넣고 빼고, 누르고, 글자를 쓴다.
set -eu
cd "$(dirname "$0")/../../.."
export OL_RIGHTS=1
. tests/platform/macos/common.inc
alone
fixture large --single; large=$id
fixture several; several=$id
fixture single --single; single=$id
start_demo --full-test "$t/r.json" "${1:-1}" "$large" "$t" "$several" "$single"
finish_demo 400 r.json > "$t/out.txt"
python3 -I tests/platform/macos/full-check.py "$t/r.json"
