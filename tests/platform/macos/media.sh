#!/bin/sh
# 시험 파일을 변환하고 JSONL 결과를 남긴다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
dir="$t/input"
mkdir "$dir"
python3 -I - "$dir/photo.png" <<'PY'
import struct, sys, zlib
w, h = 1600, 1200
rows = b"".join(b"\0" + bytes(c for x in range(w) for c in ((x * 255 // w), (y * 255 // h), ((x // 40 + y // 40) % 2) * 200)) for y in range(h))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))
PY
sips -s format heic "$dir/photo.png" --out "$dir/photo.heic" >/dev/null
cat > "$dir/pdf.swift" <<'SWIFT'
import AppKit
for (name, pages) in [("doc.pdf", 3), ("doc2.pdf", 1)] {
    var box = CGRect(x: 0, y: 0, width: 595, height: 842)
    let c = CGContext(URL(fileURLWithPath: CommandLine.arguments[1] + "/" + name) as CFURL, mediaBox: &box, nil)!
    for p in 1...pages {
        c.beginPDFPage(nil)
        NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
        ("시험 문서 \(p)쪽" as NSString).draw(at: NSPoint(x: 72, y: 700), withAttributes: [.font: NSFont.systemFont(ofSize: 40)])
        c.endPDFPage()
    }
    c.closePDF()
}
SWIFT
swift "$dir/pdf.swift" "$dir" 2>/dev/null
cp example/operating-layer-motion-study.mp4 "$dir/clip.mp4"
say -v Yuna -o "$dir/korean.aiff" "안녕하세요. 오늘은 파일 도구를 시험합니다. 이 소리는 컴퓨터가 만든 목소리입니다."
say -v Samantha -o "$dir/english.aiff" "Hello. This is a short test of the file tools."
cargo run --offline -q --profile fast -p ol-platform-macos --example file_tools -- "$dir" > "$t/media.jsonl"
[ -s "$t/media.jsonl" ]
[ -z "$(find "$dir" -name '.operating-layer*' -print)" ]
python3 -I - "$t/media.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    result = json.loads(line)
    if not result['ok']:
        sys.exit(result['check'])
PY
