#!/bin/sh
# 입력 없이 화면만 확인하고 77로 종료.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
preview today,set-atlas "계산기와 사전을 실행하는 문맥 시험 제외"
