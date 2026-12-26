#!/bin/sh
# ALONE=1 필요. 작업 기억 시험. 시험용 클립보드를 따로 만들어 쓰므로 사용자가 복사해 둔 것은 읽지도 바꾸지도 않는다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
printf "가상 회의록\n둘째 줄\n" > "$t/화면.txt"; cupsfilter "$t/화면.txt" > "$t/화면.pdf" 2>/dev/null; sips -s format png -Z 2000 "$t/화면.pdf" --out "$t/화면.png" >/dev/null
start_demo --recall-test "$t/r.json" "$t"
finish_demo 42 r.json
python3 -I - "$t/r.json" <<'PY'
import json, sys
a, b = json.load(open(sys.argv[1]))[:2]
if (a['rememberedWhileOff'] or a['hits'] != [1, 1, 0, 0] or b['whilePaused']
        or b['fromExcludedApp'] or not b['copiedBack'] or not b['notDoubled']):
    sys.exit(1)
PY
