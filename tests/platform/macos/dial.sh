#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview dial,slider "음량 변경과 파일 드롭 제외"
