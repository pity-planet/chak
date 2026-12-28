#!/bin/sh
# 앱 두 개를 서로 다른 컴퓨터처럼 켜서, 실제 화면의 버튼으로 연결하고 클립보드와 파일을 주고받는다.
# 클립보드는 시험용 두 개를 쓰고, 사용자의 클립보드와 다운로드 폴더는 건드리지 않는다. 통신은 이 컴퓨터 안에서만 한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
export OL_TEST_LOCKED=1
mkdir -p "$t/보낼 것/사진 모음/안쪽"
python3 -I - "$t/보낼 것" <<'PY'
import os, sys
d = sys.argv[1]
open(d + "/사진 모음/안쪽/하나.jpg", "wb").write(os.urandom(700_001))
open(d + "/사진 모음/둘.txt", "w").write("둘")
with open(d + "/큰 영상.mov", "wb") as f:
    for _ in range(200): f.write(os.urandom(1 << 20))
PY
pids=
for who in a b; do
    h="$t/home-$who"; mkdir -p "$h/Downloads"
    if [ $who = a ]; then port=47731 other=47732 name="거실 맥"; else port=47732 other=47731 name="서재 PC"; fi
    HOME="$h" CFFIXED_USER_HOME="$h" OL_TEST_CLIPBOARD="-$who" OL_SHARE_PORT=$port OL_SHARE_NAME="$name" \
        "$app" --demo --share-test "$t/$who.json" "$t" $who $other 2>"$t/$who.err" &
    children="$! $children"; pids="$pids $!"
done
i=0; while { [ ! -s "$t/a.json" ] || [ ! -s "$t/b.json" ]; } && [ $i -lt 400 ]; do sleep 0.25; i=$((i+1)); done
sleep 1
cat "$t/a.err" "$t/b.err"
python3 -I - "$t/a.json" "$t/b.json" <<'PY'
import json, sys
bad = 0
for p in sys.argv[1:]:
    r = json.load(open(p))
    for x in r["results"]:
        print("됨   " if x["ok"] else "안 됨", p[-6], x["part"], "/", x["what"], x["detail"] if not x["ok"] or "시간" in x["what"] or "보내기" in x["what"] or "쉬는" in x["what"] else "")
    bad += r["failed"]
    print("작은 버튼", r["smallTargets"])
print("안 됨", bad)
sys.exit(bool(bad))
PY
