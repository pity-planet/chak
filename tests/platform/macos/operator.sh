#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview set-operator "음량 변경과 외부 명령 실행 제외"
