#!/bin/sh
# tiles는 작업 중 가능. 전체 또는 alarm, games, drop은 ALONE=1 필요.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
case "${1:-}" in
    tiles) set -- tiles ;;
    '') alone; set -- alarm drop games tiles ;;
    alarm|games|drop) alone; set -- "$1" ;;
    *) exit 2 ;;
esac
base=$t
for part do
    t="$base/$part"
    mkdir "$t"
    if [ "$part" = tiles ]; then
        # flow targets button[data-tile] in the shelf webview.
        start_demo --flow-test "$t" memo,calc,clock 1
        finish_demo 60 done
        for tile in memo calc clock; do
            grep -Fq "$tile unfolded: true," "$t/err.txt" || exit 1
        done
    else
        start_demo --clock-test "$t/r.json" "$t" --only "$part"
        finish_demo 90 r.json "$part"
        if [ "$part" = drop ]; then
            [ -s "$t/drop-b.png" ] || exit 1
        else
            python3 -I - "$part" "$t/r.json" <<'PY'
import json, sys
part = sys.argv[1]
row = json.load(open(sys.argv[2]))[0][part]
keys = ('lockedBefore','openedInBreak','lockedAfter') if part == 'games' else (
    'planned','offAfterOnce','clicked','quiet','dropGone')
if not all(row[k] is True for k in keys):
    sys.exit(1)
if part == 'alarm' and not 280 <= row['againIn'] <= 300:
    sys.exit(1)
PY
        fi
    fi
done
