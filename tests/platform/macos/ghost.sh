#!/bin/sh
# ALONE=1 필요. 시험 창을 여러 빠르기로 Slide Over에 넣었다 빼고, 그때마다 화면에 남은 창이 없는지 본다.
set -eu
cd "$(dirname "$0")/../../.."
export OL_RIGHTS=1
. tests/platform/macos/common.inc
alone
fixture several
one="$id=${children%% *}"
fixture single --single
two="$id=${children%% *}"
start_demo --ghost-test "$t/r.json" "$one" "$two"
finish_demo 100 r.json >/dev/null
python3 -I - "$t/r.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
# 메뉴 막대의 아이콘(25)은 옆 아이콘이 바뀌면 조금씩 옮겨지므로 세지 않는다.
own = lambda r: sorted(tuple(round(v) for v in w[:5]) for w in r["own"] if not (w[0] == 25 and w[2] == 0))
bad = 0
rest = own(rows[1])
for r in rows[1:]:
    # 화면에 보이는 크기로 남은 앱의 창
    left = [[w for w in a if w[5] > 0.02 and w[1] < 1270 and w[3] > 30] for a in r["apps"]]
    more = [w for w in own(r) if w not in rest]
    print(r["app"], r["how"], "나와 있음" if r.get("is") else "들어감", "| 더 남은 우리 창", more, "| 앱 창", [len(x) for x in left], [a[:1] for a in r["apps"]][r["app"]], r.get("wrong") or "")
    bad += bool(more) and not r.get("is")
    # 창이 하나인 앱은 통째로 숨어 구석에도 남지 않는다.
    if r["app"] == 1 and not r.get("is") and r["apps"][1]:
        print("  구석에 남음", r["apps"][1]); bad += 1
lost = [r["how"] for r in rows[1:] if r.get("wrong")]
if lost:
    print("앱을 잃어버림", lost); bad += 1
print("남은 것이 있는 경우", bad)
sys.exit(bool(bad))
PY
