# Stage 13 — 창작 자료 통합·메타데이터·미리보기
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 12
- 필수 추적 ID: AT01 AT02 AT03 AT04 AT05
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- asset links vs copy imports, thumbnails from authorized local ref, image/video/document/audio metadata, user existing audio waveform analysis only. open source app / sandbox preview, missing relink.
- tags/notes/rating/project collections, gallery/list virtualized, filter sort, project multi-ref dedupe. batch convert Flow reused, export selected manifest/contact sheet.
- Cache LRU/size, file updates path mapping, delete reference not source, invalid decoder/oversize fallback.
- Test mixed synthetic dataset (licensed fixtures), missing file, changed path, multiple project link, cache cap, permission denied, actual metadata correctness/manifest export.

## 산출물
asset service/UI, cache benchmarks, gallery/list and export files, source integrity.
## 종료 게이트
AT01~05 actual refs and metadata, source files unchanged, preview fallback.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 13 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
