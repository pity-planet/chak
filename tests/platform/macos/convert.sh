#!/bin/sh
# ALONE=1 필요. macOS가 할 수 있는 변환을 시험용 앱에서 실제로 해 보고, 우리 코드가 아닌 macOS 도구(sips, afinfo, mdls, textutil)로 결과를 연다.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
swift - "$t/그림.png" <<'SW' 2>/dev/null
import AppKit
let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 900, pixelsHigh: 600, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: r)
NSGradient(starting: .orange, ending: .blue)!.draw(in: NSRect(x: 0, y: 0, width: 900, height: 600), angle: 40)
try! r.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
SW
say -v Yuna -o "$t/소리.aiff" "시험용 소리입니다" 2>/dev/null || say -o "$t/소리.aiff" "test"
afconvert -f WAVE -d LEI16 "$t/소리.aiff" "$t/소리.wav"; rm "$t/소리.aiff"
printf '가상 보고서\n첫째 줄입니다.\n둘째 줄입니다.\n' > "$t/글.txt"; textutil -convert docx "$t/글.txt" -output "$t/글.docx"; rm "$t/글.txt"
cp example/operating-layer-motion-study.mp4 "$t/영상.mp4"
start_demo --convert-test "$t/r.json" "$t"
finish_demo 90 r.json
echo "== 다른 프로그램으로 연 결과"
for f in "$t"/*; do case "$f" in
  *.heic|*.jpg|*.jpeg|*.webp|*.png) sips -g format -g pixelWidth -g pixelHeight "$f" | tr '\n' ' '; echo ;;
  *.flac|*.m4a|*.mp3|*.wav) echo "$(basename "$f"): $(afinfo "$f" | grep -E 'Data format|estimated duration' | tr '\n' ' ')" ;;
  *.mp4) file "$f" ;;
  *.pdf) echo "$(basename "$f"): $(file -b "$f")" ;;
  *.txt) case "$f" in *err.txt) ;; *) echo "$(basename "$f"):"; cat "$f"; echo ;; esac ;;
esac; done
echo "$t"
python3 -I - "$t/r.json" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
if len(rows) != 12 or any(row['made'] and not row['sourcesUnchanged'] for row in rows):
    sys.exit(1)
if not any(row['status'] == 'succeeded' for row in rows):
    sys.exit(1)
PY
