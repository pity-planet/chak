#!/bin/sh
# ALONE=1 필요. 파일 정리 규칙과 자료함 시험. target 안에 새 폴더를 만들고 그 안에 직접 만든 파일만 다룬다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
cp example/operating-layer-motion-study.mp4 "$t/움직임.mp4"
start_demo --files-test "$t/r.json" "$t"
finish_demo 48 r.json
