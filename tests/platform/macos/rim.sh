#!/bin/sh
# ALONE=1 필요. Slide Over가 나와 있을 때 다른 창과 바탕화면을 누르고, 테두리가 깜빡이지 않는지 본다.
set -eu
cd "$(dirname "$0")/../../.."
export OL_RIGHTS=1
. tests/platform/macos/common.inc
alone
fixture single --single; single=$id
fixture several --slim; several=$id
fixture other --single; other=$id
kind=${1:-}; if [ "$kind" = same ]; then set -- "$several" "$several" "$single"; else set -- "$single" "$several" "$other"; fi
start_demo --rim-test "$t/r.json" "$@"
finish_demo 140 r.json > "$t/out.txt"
python3 -I tests/platform/macos/rim-check.py "$t/r.json" "$kind"
