#!/bin/sh
# ALONE=1 필요. 휴식 도구를 우리 패널 안에서 실제로 눌러 보는 시험.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
# Initialize the isolated database before opening the game menu.
start_demo --flow-test "$t" side 1
finish_demo 30 done
[ -f "$d/operating-layer.db" ]
sqlite3 "$d/operating-layer.db" "insert or replace into settings(key,value) values('games_anytime','on');"
start_demo --games-test "$t/r.json" "$t"
finish_demo 36 r.json
python3 -I - "$t/r.json" <<'CHECK'
import json, sys
chess, drift = json.load(open(sys.argv[1]))
if not all(chess['chess'][k] is True for k in ('opened','clicked','pawnOnE4','illegalMoveRefused','undone')) or not drift['drift']['described']:
    sys.exit(1)
CHECK
