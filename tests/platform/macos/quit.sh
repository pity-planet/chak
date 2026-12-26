#!/bin/sh
# 앱을 정상 종료한다(사용자가 종료를 고른 것과 같다). kill로 끝내면 macOS가 시험 중간의 창 위치를 기억한다.
for id in "$@"; do
  osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationsWithBundleIdentifier('$id').js.map(a => a.terminate).length" >/dev/null
done
