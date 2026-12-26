# Stage 09 — 선택 휴식 도구
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 08
- 필수 추적 ID: M06 M07 M08
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- generic chess/solitaire standard rules, original UI assets and game code; optional chess opponent engine license/source, no specific proprietary game recreation.
- original retro small arcade inspired by low-distraction break concept, unique art/mechanics/layout/levels, no protected music/assets.
- optional app modules off by default, local save optional, input focus never global hook, pause/close stops loops, 5min reminder setting, no notifications or ads.
- test chess legal move/mate/castling/promotion, solitaire valid move/win/undo/new seed, arcade input collision/score/pause/reset.

## 산출물
three playable mini tools, original assets, tests and hidden RAF check.
## 종료 게이트
M06~08 실제 play and pause, disable off, license audit.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 09 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
