# Stage 08 — 집중형 런처·위젯·마이크로 도구
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 07
- 필수 추적 ID: L02 L03 L04 L05 L06 L07 L08 L09 L10 M02 M03 M04 M05
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- dashboard grid widget editor drag/keyboard reorder; date clock timezone battery, weather via optional provider (city/last timestamp), opt-in mobile steps, calendar/ICS, habits/checklist. provider/grant N/A real state.
- focus friction allowlisted apps code challenge/delay/override, no fake universal blocking, per-app foreground duration and longest break from opt-in local events, exclusions/full clear. Do Not Disturb compliant approved pager + source call/return.
- M01 existing timer dashboard integration; notes CRUD & search; calculator safe evaluator and unit conversions; D-day repeating/date boundaries; checklist.
- dark/light/LCD monochrome/amber/blue/color pixel independent theme, reduce motion/high contrast/Korean labels. mobile widgets integration.
- Test timezone daylight saving, no weather/steps device, airplane mode, no permission, app challenge cancel and bypass setting, idle vs locked, notes persistence, calculator invalid input, dday repeat, widget resize, accessible keyboard.

## 산출물
real widget models/services, friction and usage metrics, notes/timer/calculator/etc, fixture tests and device evidence.
## 종료 게이트
L02~10, M02~05 at real data/permissions or explicit missing; M01 remote timer sync; no synthetic metric as real.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 08 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
