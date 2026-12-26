#!/bin/sh
# 사용량 표시의 다섯 단계 촬영을 확인한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
start_demo --meter-test "$t"
finish_demo 60 done
for phase in a-open b-arm c-next d-sheet e-close; do
    [ -s "$t/$phase-rest.png" ] || exit 1
done
