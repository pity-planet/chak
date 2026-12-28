#!/bin/sh
# 파일 찾기와 저장 공간을 실제 화면에서 눌러 본다. 홈 폴더와 휴지통은 시험용으로 만든 것을 쓰고, 사용자의 파일 이름은 읽지 않는다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
export OL_TEST_LOCKED=1 OL_FIND_HOME="$t/home" OL_TEST_TRASH="$t/trash"
mkdir -p "$OL_TEST_TRASH"
python3 -I - "$OL_FIND_HOME" <<'PY'
import os, sys
home = sys.argv[1]
MB = 1_000_000
for path, size in {
    "Documents/일/보고서 최종.hwp": 0.2, "Documents/일/보고서 초안.hwp": 0.1, "Documents/일/2026 예산.xlsx": 0.3, "Documents/집/임대 계약서.pdf": 2.4, "Documents/집/설명서.pdf": 6,
    "Pictures/여행/바다.jpg": 4, "Pictures/여행/숲.jpg": 5, "Pictures/산책.jpg": 3, "Movies/긴 영상.mov": 60, "Movies/짧은 영상.mp4": 14, "Movies/편집/조각 1.mov": 9, "Movies/편집/조각 2.mov": 7,
    "Music/연습 녹음.wav": 12, "Downloads/설치.dmg": 11, "Downloads/자료.zip": 8, "작업/웹/node_modules/pkg/a.js": 22, "작업/웹/src/main.ts": 0.05, "작업/사진 원본/한 장.raw": 18,
    "Library/Caches/시험 앱/cache.db": 25, "Library/Messages/chat.db": 5, "Library/Fonts/서체.ttf": 3,
}.items():
    p = os.path.join(home, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "wb") as f:
        f.write(os.urandom(65536) * int(size * MB / 65536 + 1))
film = open(os.path.join(home, "Movies/긴 영상.mov"), "rb").read()
for path, change in {"Downloads/긴 영상 (1).mov": 0, "Desktop/긴 영상 복사본.mov": 0, "작업/거의 같은 영상.mov": 1}.items():
    p = os.path.join(home, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    middle = len(film) // 2
    open(p, "wb").write(film[:middle] + bytes([film[middle] ^ change]) + film[middle + 1:])
PY
start_demo --find-test "$t/find.json" "$t"
finish_demo 90 find.json >/dev/null || true
python3 -I - "$t/find.json" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
for x in r["results"]:
    print("됨   " if x["ok"] else "안 됨", x["part"], "/", x["what"], "" if x["ok"] else x["detail"])
print(f"됨 {r['passed']}, 안 됨 {r['failed']}, 작은 버튼 {r['smallTargets']}")
sys.exit(bool(r["failed"]))
PY
