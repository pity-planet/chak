"""qa/FEATURE_TRACEABILITY.csv에서 IMPLEMENTATION_STATUS.md의 최초 표를 만든다. 이미 있으면 덮어쓰지 않는다."""
import csv, pathlib, sys
root = pathlib.Path(__file__).resolve().parent.parent
out = root / "IMPLEMENTATION_STATUS.md"
if out.exists():
    sys.exit("IMPLEMENTATION_STATUS.md already exists")
rows = list(csv.DictReader(open(root / "qa/FEATURE_TRACEABILITY.csv", encoding="utf-8-sig")))
assert len(rows) == 109 and len({r["ID"] for r in rows}) == 109
L = ["# IMPLEMENTATION_STATUS", "",
     "상태: TODO, IN_PROGRESS, IMPLEMENTED_UNVERIFIED, PASS, BLOCKED, UNSUPPORTED, N/A. PASS는 그 플랫폼 실제 기기에서 확인한 경우만 쓴다.", "",
     "| ID | 기능 | 단계 | macOS | Windows | mobile | 구현 위치 | test/evidence | 제한·다음 행동 |",
     "|---|---|---|---|---|---|---|---|---|"]
L += [f"| {r['ID']} | {r['기능']} | {r['단계'][:2]} | {r['macOS']} | {r['Windows']} | {r['mobile']} | | | |" for r in rows]
out.write_text("\n".join(L) + "\n", encoding="utf-8")
print(len(rows), "rows")
