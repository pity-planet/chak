# Stage 07 — 모바일 Controller + AI 진행 상태
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 06
- 필수 추적 ID: R01 R02 R03 R04 R05 R06 R07 G01 G02 G03 M01
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- Stage 00 security ADR finalize mobile approach. QR+explicit short confirmation and fingerprint, trusted encryption/TLS, actor scoped session, device list/revoke, LAN listener toggle, expiry/nonces/replay/allowlist/rate limit.
- controller responsive landscape/portrait with actual host name/status, device select, dial/slider/virtual desk/app launch/timer/media/widgets. Host brightness/volume readback, ack/error/stale. Reconnect and offline disabled.
- Claude Code official event/hooks integration verified, local emitter start/working/waiting/completed/error/stale; summary optional, terminal jump, user approval waiting but never auto approve. G02 optional AI provider local/external, consent vault.
- M01 timer/stopwatch service: start/pause/resume/reset, monotonic elapsed and sleep/resume, local state event. Agent status and timer live updates on remote. host lock restrict actions. Unauthorized HTTP/CORS/CSRF/cert/replay tests & revoked device, fake host, command scope.
- Mac & Windows actual host + iOS/Android tests (at least separate records); document no external WAN by default.

## 산출물
mobile controller source/packaging instructions, authenticated host service, official agent adapter, actual paired devices video, security integration tests.
## 종료 게이트
R01~07 + G01~03 + M01 scopes & actual device/action ACK, optional external AI off works; auth failure blockers.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 07 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
