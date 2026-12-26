# Stage 11 — 파일 자동화·규칙·중복
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 10
- 필수 추적 ID: FL01 FL02 FL03 FL04 FL05 FL06
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- user-selected folder watch with debounce, ignore partial downloads, permissions revocation, bounded scan and self-trigger dedupe.
- rule builder conditional metadata/content and verified parser; dry-run preview, safe rename/copy/move/convert/archive action, real byte validation, collision policy, Run journal. require approval for file movement until explicitly saved rule enabled.
- SHA duplicate detection and review; no irreversible delete. filename suggestion Korean/date handling/reserved Windows chars. undo compensation (conflicts show).
- queue batching, retry/cancel, schedule & backoff, partial results, watcher recursion and sleep recovery.
- Test temp fixture group, wrong MIME, duplicate, same name, symlink/reparse, output collision, permission denied and watcher loop/recovery.

## 산출물
rule model and actual watcher/ledger, preview, undo and regression tests on both OS.
## 종료 게이트
FL01~06 real files, source integrity and undo; automatic rules opt-in, no permanent deletion.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 11 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
