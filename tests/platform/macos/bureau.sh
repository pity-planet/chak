#!/bin/sh
# ALONE=1 필요. 직접 만든 문서만 사용한다. 외부 HWP 제외.
set -eu
cd "$(dirname "$0")/../../.."
. tests/platform/macos/common.inc
alone
printf '가상 회의록\n담당 홍가상 010-0000-0000\n주민번호 000101-3000000\n끝\n' > "$t/글.txt"
textutil -convert docx "$t/글.txt" -output "$t/글.docx"
cupsfilter "$t/글.txt" > "$t/글.pdf" 2>/dev/null
sips -s format png -Z 2200 "$t/글.pdf" --out "$t/찍은것.png" >/dev/null
start_demo --bureau-test "$t/r.json" "$t"
finish_demo 90 r.json
for f in "$t"/*가림*; do
    [ -f "$f" ] || exit 1
    case "$f" in
        *.docx) unzip -p "$f" > "$t/check" ;;
        *) cp "$f" "$t/check" ;;
    esac
    if grep -aEq '000101|0000-0000|홍가상' "$t/check"; then exit 1; fi
done
textutil -convert txt -stdout "$t/가상 평가 결과.docx"
unzip -tq "$t/증빙.zip"
unzip -tq "$t/취합.xlsx"
