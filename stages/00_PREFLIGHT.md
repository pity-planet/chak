# Stage 00 — 기존 상태 검사 및 기술 위험 spike
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 없음
- 필수 추적 ID: P01
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- 현재 git/status/환경/OS SDK/컴파일러/패키지 도구/가용 테스트 장치를 확인. 기존 사용자 파일을 변경하지 않는다. 자료 6장/동영상 4개와 docs/00 타임라인 읽고 모든 ID 확인.
- ADR에 Tauri 2 + Rust, TS UI(Svelte 또는 Vanilla), native Mac/Windows wrapper 선택 근거, 버전 lock, target OS, 모바일 방식 후보를 명시.
- API 위험 spike: macOS AX+CGEvent 파일 선택 gate 및 panel/screen behavior; Windows UIA/Win32/가상 데스크톱/밝기; media metadata/lyrics provider scopes; Android/iOS 건강/알림 권한; Claude Code official events; HWP/HWPX engine. 각 public SDK 문서/최소 compile/test 가용성 확인.
- 실제 OS를 사용할 수 없으면 그 항목은 UNVERIFIED, 검증 환경 확보 방법 제안. 사용자 비용/권한 승인 필요사항 정리.
- 구현 순서, 각 feature ID 담당 stage, 실제 test 장치, 성능 baseline, 라이선스 표. 기존 프로젝트 있으면 backup/branch.

## 산출물
기술 ADR, environment report, 전체 ID 매핑, 권한 및 위험 리스트, 테스트 fixture 계획. 부적합하거나 미확인 API 명시.
## 종료 게이트
P01 계획 검증; 아직 제품 native 기능은 PASS 아님. 기술 스택/OS 범위/비용·권한 범위 승인 필요한 부분을 질문하고 대기.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 00 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
