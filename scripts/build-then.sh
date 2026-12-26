#!/bin/sh
# 시험용 앱을 새로 만들고, 성공했을 때만 뒤의 명령을 실행한다. 사용법: scripts/build-then.sh tests/platform/macos/phone.sh
set -eu
cd "$(dirname "$0")/.."
scripts/dev-app.sh test >target/build.log 2>&1 || { grep -A8 '^error' target/build.log; echo "빌드 실패: 시험을 실행하지 않았습니다."; exit 1; }
"$@"
