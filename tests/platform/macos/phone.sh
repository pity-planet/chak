#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview set-remote "휴대폰 앱 실행과 음량 변경 제외"
