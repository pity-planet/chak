#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview today,games,set-bureau,dial,slider "영상 녹화와 외부 앱 조작 제외"
