# Stage 01 — 공통 host, command, tray, persistence, capability
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 00
- 필수 추적 ID: P02 P03 P04 W01
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- Tauri host와 minimal TS UI scaffold, Rust core/platform adapters, command schema, errors/events, test-only mock 별도, platform-specific cfg. native menu bar/tray, actual show/hide, single instance, settings, optional launch-at-login toggle.
- SQLite migrations, project/widget/permission/job/history metadata stores, OS vault interface, local-only default, module on/off, global pause and quit.
- Global shortcut 등록/충돌/변경/해제; 기본 상태는 main window 없이 tray only. startup에 heavy engines 안 띄운다.
- CI Mac/Win runner, typecheck/lint/cargo/unit/integration. synthetic demo mode isolated. core command input/permission error, crash cleanup, storage migration.
- performance script: warm/cold start, process tree RSS, CPU, idle frame callbacks. 정확히 actual process 측정.

## 산출물
native host 두 OS build 시도, trayed app, basic commands/permissions, migration tests and diagnostics.
## 종료 게이트
W01 트레이와 단축키 실제 호출/종료; P02 baseline, P03 local no AI 기본, P04 접근성 기본 navigation. 미검증 플랫폼 명시.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 01 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
