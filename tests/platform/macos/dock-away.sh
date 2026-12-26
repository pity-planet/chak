#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview set-dock "시스템 Dock 재시작 제외"
