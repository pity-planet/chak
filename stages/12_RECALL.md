# Stage 12 — 로컬 작업 기억과 검색
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 11
- 필수 추적 ID: RC01 RC02 RC03 RC04 RC05
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- opt-in sources clipboard changes, recent explicit documents/URLs/manual screenshot; exclusion sensitive apps/types and lock, no constant capture, events throttling.
- SQLite FTS search index Korean tokenizer/normalization benchmark, typed source open action, time/project filter, snippet; optional projected local embedding only on demand. User selects index scope and retention/size.
- delete/clear/rebuild/retention/index eviction propagate, pause immediate, no plaintext credentials in log, approved screenshots only.
- Test synthetic 50k metadata, Korean query, file move/missing, confidential exclusions, revoke, elapsed retention, deletion row/FTS/cache, offline searches.

## 산출물
privacy dashboard + indexed search + real copy/event ingestion opt-in; perf and delete tests.
## 종료 게이트
RC01~05 real local search/recording state, actual privacy pause/delete; no full activity capture.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 12 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
