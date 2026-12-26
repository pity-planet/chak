#!/bin/sh
# ALONE=1 필요. 전체 화면 촬영을 막고 임시 소켓에 가상 상태만 보낸다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
[ -x /usr/bin/sandbox-exec ] || exit 77
alone
start_demo --progress-test "$t/r.json" 9 "$t"
ticks=50
until [ -e "$t/r.json.ready" ] && [ -S "$d/agent.sock" ]; do
    [ "$ticks" -gt 0 ] || exit 1
    ticks=$((ticks - 1))
    sleep 0.2
done
sleep 6
python3 -I - "$d/agent.sock" <<'PY'
import json, socket, sys, time
for status in ('working', 'waiting_for_approval', 'working', 'completed'):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(1)
        s.connect(sys.argv[1])
        s.sendall(json.dumps(dict(session='fixture', status=status)).encode())
    time.sleep(0.7)
PY
finish_demo 24 r.json
python3 -I - "$t/r.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
states = {s['status'] for row in rows for s in row.get('sessions', [])}
if not rows[0]['connect'] or rows[-1]['disconnect'] is not False or not {'working','waiting_for_approval','completed'} <= states:
    sys.exit(1)
PY
