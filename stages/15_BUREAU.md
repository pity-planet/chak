# Stage 15 — 한국 사무행정 문서 도구
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 14
- 필수 추적 ID: B01 B02 B03 B04 B05 B06 B07 B08
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- format detection plus HWP/HWPX/PDF/DOCX/XLSX/CSV capability adapters. HWP binary licensed local tool if supported, HWPX zip/XML safe parse, actual output tests; reject protected DRM/macro/password bypass.
- OCR opt-in module, Korean extract/table/page/cell provenance, CSV/XLSX export, data validation rows/duplicates/missing. PDF/document text and table comparison.
- PII masking preview and safe output, underlying text/attachments metadata check, redact output independently using text extraction/copy inspection; Excel hidden sheets/comments/formulas review. No overlay-only.
- 73-like anonymized synthetic evaluation docs to aggregate people/overall/comments by category, source map and discrepancy report. evidence folder manifest/ZIP, report draft Markdown/DOCX, deterministic template default; optional AI consent.
- queue/batch logs/atomic results; original hashes unchanged. tests corrupted HWPX/zip bomb, unsupported HWP, encodings, malformed XLSX, compare/extract/redact hidden text, partial error.

## 산출물
actual local result files incl. spreadsheet/source map, redaction verification evidence, format capability table and user-approved install path.
## 종료 게이트
B01~08 actual output content reconciliation, HWP unsupported clearly reported if no engine, no data sent without consent.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 15 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
