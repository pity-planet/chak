#!/bin/sh
# ‘오늘’의 모든 기능을 실제 화면에서 눌러 보고 저장된 결과까지 확인한다. 창은 보이지 않게 하고, 소리를 내지 않으며,
# 포인터·키보드·포커스를 쓰지 않아 다른 일을 하는 동안 돌려도 된다. 캘린더와 미리 알림은 가짜로 시험한다.
# 날씨는 open-meteo.com에 실제로 묻는다(서울·부산·파리와 없는 이름 하나).
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
export OL_TEST_LOCKED=1
fail=0
for part in first again; do
    start_demo --today-test "$t/$part.json" "$t" "$part"
    finish_demo 300 "$part.json" >/dev/null || fail=1
    cat "$t/$part.md"
    python3 -I - "$t/$part.json" <<'PY' || fail=1
import json, sys
r = json.load(open(sys.argv[1]))
print(f"됨 {r['passed']}, 안 됨 {r['failed']}, 작은 버튼 {r['smallTargets']}")
sys.exit(bool(r["failed"]))
PY
done
exit $fail
