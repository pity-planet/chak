# Stage 04 — 전역 명령·시스템 다이얼·앱 런처
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 03
- 필수 추적 ID: S01 S02 S03 S04 S05 L01 L11
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- 실제 설치 앱 식별 및 launch, 검색/즐겨찾기, radial launcher 및 grid/list로 같은 action, Command Palette (한국어/IME), window utility route.
- corner dial + edge slider, 실제 밝기/볼륨/음소거 적용+readback, 디스플레이/출력장치 식별, native API 후보 스파이크 검증. 밝기 hardware unsupported fallback OS settings, fake percentage 금지.
- virtual desktop step W09 연결, local gestures, rate-limit set and final ack. 화면 모서리 충돌 방지.
- explicit selected file/text/app context command 추천, scope and permission, clear result.
- 테스트: 실제 volume 변화/brightness 지원기기, mute, output/monitor 변경, unsupported, 충돌, 입력 keyboard/drag/wheel and reduced motion.

## 산출물
palette/launcher/dial/slider native surfaces, command registry, real readback and capability tests.
## 종료 게이트
S01~05 실제 기기 결과; L01 설치 앱 실행, L11 실제 파일 context로 actions 달라짐; fully unsupported 환경 표시.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 04 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
