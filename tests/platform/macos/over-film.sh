#!/bin/sh
# Slide Over 카드가 방울로 나와 테두리에 매달리고 돌아가는 모습을 시험용 앱으로 찍는다. 사용자의 창은 찍히지 않는다.
set -eu
cd "$(dirname "$0")/../../.."
t="$(mktemp -d "$PWD/target/over.XXXXXX")"
open -g -n "target/fixture/OL Fixture.app" --args "$t/frames.json"; sleep 1.2
trap 'pkill -f "MacOS/fixture $t" || true' EXIT
OL_FILM="$t" tests/platform/macos/over-look.sh local.operatinglayer.fixture
python3 -I -c 'import json,sys; print("눌린 횟수", [w["presses"] for w in json.load(open(sys.argv[1]))])' "$t/frames.json"
echo "$t"
