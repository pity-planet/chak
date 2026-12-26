# Stage 16 — 통합 UX·성능·양 OS 출시
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 15
- 필수 추적 ID: P05 P06 P07
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- 전체 qa/FEATURE_TRACEABILITY.csv ID vs code/test/evidence audit. 모든 previous stage gaps classify and close or explicitly BLOCKED/UNSUPPORTED; no silent pruning.
- docs/02/03 visual consistency with original design interpretation; focus/keyboard/contrast/reduced motion/Korean and mixed DPI. 13 end-to-end qa scenarios both OS and mobile.
- performance baseline vs targets, idle memory/CPU/frame callbacks, search, file jobs, startup; fix failures via event driven/lazy/thread pool. uninstall hooks stop and user data export/delete.
- Mac + Windows installers, target matrix, CI clean builds/checksum/docs/licenses/known issues, signing only provided cert, unsigned clearly test. controller install instructions, actual demo walkthrough (60–90s, no protected music).
- final handoff with product docs updates, screenshots, release notes, actual test evidence paths, actual feature support table. Review user original videos/images and explicit new requests.

## 산출물
verified installers or clearly development-only artifacts; end-to-end actual demo MP4; release notes, checksum, privacy, test/perf report.
## 종료 게이트
P05 native compatibility, P06 security & complete traceability, P07 installer/packaging & actual video. User approval needed for unsupported mandatory targets; don't claim completed if gap.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 16 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
