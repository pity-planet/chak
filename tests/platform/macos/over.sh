#!/bin/sh
# ALONE=1 필요. 새로 만든 시험 앱 세 개로만 전환한다. 전체 화면은 찍지 않는다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
fixture first
one=$id
fixture second
two=$id
fixture front
start_demo --over-test "$t/r.json" "$one" "$two" "$id"
finish_demo 50 r.json
python3 -I - "$t/r.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
before, after = rows[0]['before'], rows[-1]['after']
if not all(before.values()) or before != after:
    sys.exit('시험 창이 복구되지 않았습니다.')
# The window itself stands beside the work, and goes out of the way again.
opened = [r['one']['bounds'] for r in rows if r.get('command') in ('over.open_app', 'over.toggle')][:3]
beside, away, again = opened
if beside == before['one']['bounds'] or beside != again or away['x'] <= beside['x'] or away['y'] <= beside['y']:
    sys.exit('Slide Over로 창이 드나들지 않았습니다.')
PY
