#!/bin/sh
# 앱의 모든 화면을 찍어 레퍼런스와 비교한다. 사용법: gallery.sh [찍을 이름, 쉼표로 여러 개 | all] [저장 폴더]
# 사용자의 창 목록이 담길 수 있어 결과는 target 안에만 두고 저장소에 넣지 않는다.
set -eu
cd "$(dirname "$0")/../../.."
t="$PWD/target/gallery/${2:-now}"
mkdir -p "$t"; rm -f "$t/done"
python3 -I - "$t/사진.png" <<'PY'
import struct, sys, zlib
w, h = 1200, 800
rows = b"".join(b"\0" + bytes(c for x in range(w) for c in ((230 - y * 90 // h, 150 + y * 20 // h, 110 + y * 60 // h) if y < 520 + 30 * ((x // 60) % 3) else (60, 74 + (x * 20 // w), 84))) for y in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))
PY
python3 -I - "$t/표지.png" <<'PY'
import math, struct, sys, zlib
n = 480
def px(x, y):
    d = math.hypot(x - 300, y - 190)
    if d < 96: return (250, 214, 92)
    if y > 330 + 40 * math.sin(x / 70): return (28, 44, 98)
    if y > 260 + 34 * math.sin(x / 55 + 2): return (196, 60, 84)
    return (238, 128 + y // 6, 104)
rows = b"".join(b"\0" + bytes(c for x in range(n) for c in px(x, y)) for y in range(n))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))
PY
python3 -I tests/platform/macos/covers.py "$t"
open -g -n ${OL_TEST_LOCKED:+--env OL_TEST_LOCKED=1} --stderr "$t/err.txt" "target/test-app/Operating Layer.app" --args --demo --gallery "$t" "$(date +%Y-%m-%d)" "${1:-all}"
i=0; while [ ! -s "$t/done" ] && [ $i -lt 600 ]; do sleep 0.3; i=$((i+1)); done
cat "$t/err.txt"; ls "$t"
