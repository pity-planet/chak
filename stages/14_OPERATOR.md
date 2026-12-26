# Stage 14 — 노드 기반 반복 작업 및 플러그인
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 13
- 필수 추적 ID: O01 O02 O03 O04 O05 O06
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- typed workflow schema graph/list, triggers manual/hotkey/schedule/folder/events, condition nodes and guarded action registry. validation DAG/cycle/rate limits, plan preview, per-node outcomes.
- implement approved command nodes: app/window/timer/note/file/convert/OS shortcuts. external HTTP/AI optional with preview & consent.
- plugin/script manifest and isolated worker permission scope, trust approval, args not shell concatenation, no admin elevation, termination and logs. plugin code not from untrusted remote.
- local pattern count suggestions to user, never auto enable. dry-run/diff match, compensation and partial error handling.
- Test injection/metacharacters, scope escape, malicious doc instructions, rate/cycles, network-denied, cancellation/timeout, dry-run acceptance and run ledger.

## 산출물
workflow editor, runner node adapters, plugin manifest sample, scoped security tests.
## 종료 게이트
O01~06 actual workflows, deny by default and user confirmation, no fake AI action.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 14 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
