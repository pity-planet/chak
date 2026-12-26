#!/bin/sh
# ALONE=1 필요. 이 실행의 시험 창만 배치하고 결과를 확인한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
fixture windows
start_demo --window-test "$t/r.json" "$frames" "$id"
finish_demo 60 r.json
