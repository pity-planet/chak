#!/bin/sh
# 창 제목으로 누르지 않고 장면을 촬영한다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
cp apps/desktop-host/icons/128x128.png "$t/표지.png"
start_demo --gallery "$t" "$(date +%Y-%m-%d)" scene
finish_demo 60 done
for image in glow-medium-off cards-medium-card pixels-wide-wall; do
    [ -s "$t/scene-$image.png" ] || exit 1
done
echo '창 전환과 게임 조작은 건너뜁니다.' >&2
exit 77
