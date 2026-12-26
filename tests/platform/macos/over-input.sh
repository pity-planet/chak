#!/bin/sh
# ALONE=1 필요. 시험 창을 Slide Over에 넣고 되돌린다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
fixture card
start_demo --over-look "$t/r.json" "$id"
finish_demo 72 r.json
echo '실제 키와 클릭 검증은 건너뜁니다.' >&2
exit 77
