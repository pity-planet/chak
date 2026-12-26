#!/bin/sh
# ALONE=1 필요. 호스트의 전역 PID 검색과 드래그 대신 시험 창 배치만 검사한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
fixture snap
start_demo --window-test "$t/r.json" "$frames" "$id"
finish_demo 60 r.json
echo '드래그 동작은 건너뜁니다.' >&2
exit 77
