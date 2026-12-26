#!/bin/sh
# 음량·밝기 키를 눌러 값이 바뀌는지, macOS 표시 대신 이 앱의 표시만 나오는지 본다. 값은 끝나고 되돌린다.
set -eu
cd "$(dirname "$0")/../../.."
t="$(mktemp -d "$PWD/target/keys.XXXXXX")"
open -g -n --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --keys-test "$t/r.json" "$t"
i=0; while [ ! -s "$t/r.json" ] && [ $i -lt 120 ]; do sleep 0.3; i=$((i+1)); done
cat "$t/r.json" "$t/err.txt"; echo "$t"
