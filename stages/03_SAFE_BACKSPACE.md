# Stage 03 — Finder Backspace + Explorer 옵션
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 02
- 필수 추적 ID: K01 K02 K03
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- docs/04 K01~03과 docs/07 권한 게이트 구현. Mac 실제 Finder foreground/file selection/AX focused edit detection, CGEvent tap 최소. keydown only, repeat/modifier/secureinput/IME exclusion, Finder standard trash action만. synthetic event recursion guard.
- macOS Accessibility/Input Monitoring permission 상태 및 사용자가 명시 opt-in하는 설정/test fixture. Finder trash capability 검증 실패 시 pass-through. 네트워크 볼륨 등 nonrecyclable 절대 삭제 X.
- Windows option OFF 기본. UIA actual Explorer file pane selected, focused role; Backspace 기존 history navigation 보호. Recycle Bin safe intent only. Modifier/other apps untouched.
- 권한 철회/일시정지/종료/탭 timeout 시 즉시 안전 비활성화. 로그에 keystroke/path/content 저장 X.
- 테스트 임시 폴더 만들고 one/multi file trash+recover, 검색/rename/IME/비선택/Trash/외장/반복/권한/포커스 race/다른 앱/수정키 negative. 두 OS 센서 결과를 기록.

## 산출물
keymap adapter, opt-in UI & safe fixture, OS test evidence 및 복구 증거.
## 종료 게이트
K01 Finder plain Backspace 선택 파일 복구 PASS / K02 모든 부정 테스트; K03 Windows actual opt-in 및 기본 OFF. 어느 하나라도 모호하면 BLOCKED, unsafe hook ship 금지.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 03 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
