# Stage 06 — 음악 반응형 데스크톱 및 테마
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 05
- 필수 추적 ID: A01 A02 A03 A04 A05 A06 A07 A08 A09
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- 승인 media provider/OS session adapter with scopes, current metadata/elapsed/play/pause/next/previous if supported, disconnect and stale. Apple Music/Spotify verify actual provider permission; no tracks or lyrics bundled.
- 독창적 scene rendering separate from references. play/pause rotating disc, artwork changes/album stack, permitted lyric data with style. missing lyric fallback. personal photo frame.
- day/night/record scene presets, monitor/keep wallpaper/framing/on-desktop/log in toggle/only playing/season. own windows/desktop integration with safe fallback. restore original background/state.
- no animation when hidden/paused when appropriate, frame-budget/perf checks. no ambient overlay intercept other window input.
- use authorized provider or isolated test media event for unit then actual device and provider integration test separately.

## 산출물
media state and artwork cache permissions, actual scene display/stop, per-provider capability, real screenshots.
## 종료 게이트
A01~09 functional options, actual metadata state and pause; unsupported provider/lyrics links clearly no mock. license & asset audit.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 06 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
