#!/bin/sh
# ALONE=1 필요. 임시 홈에 둔 데모 DB 내보내기와 삭제 후 파일 보존 확인.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
start_demo --erase-test "$t/r.json" "$t"
finish_demo 30 r.json
[ "$(cat "$d/keep.txt")" = keep ]
[ ! -e "$d/operating-layer.db" ]
[ "$(sqlite3 -readonly "$t/데이터.db" "select count(*) from items where body like '%내보낼 메모%'; pragma integrity_check;")" = "1
ok" ]
