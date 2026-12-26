# Stage 02 — 실제 창 · Slide Over · Dock
## Claude Code 실행 지시문
당신은 이 제품의 구현 엔지니어다. 루트 CLAUDE.md 계약을 우선 적용하라. 이번 단계 외 기능은 interface/fixture 정도만 준비하고 다음 단계로 넘어가지 마라.
- 선행 단계: 01
- 필수 추적 ID: W02 W03 W04 W05 W06 W07 W08 W09 W10 W11 W12
- 먼저 docs와 qa 추적표에서 해당 ID의 더 구체적인 계약을 읽고 파일 경로와 테스트 환경을 확인하라. 기존 사용자 변경을 보호한다.

## 구현 순서
- docs/04와 02/03 필독. Native owned window API 먼저 구축: edge strip/Slide Over/Palette/detached/always-on-top/PiP 작은 창. work area/DPI/multi display transforms, pin, focus policies.
- 모드 state machine 및 launch path, passive show vs explicit focus, hide after animation, ESC 원 창 복귀, resize/side flip/persist, window title bar control, no hidden RAF. overlays in fullscreen/lock opt-out.
- macOS AppKit wrapper/AX adapter, Windows HWND/UIA/Win32 adapter: enumerate, activate, move/snap, maximize/minimize/close/restore. 프리뷰 rect와 readback. 제3자 창 제약 support 표시.
- W12 사용자가 지정한 제3자 실제 창을 native edge slot에 등록, 기존 window geometry와 상태 저장, 원래 위치 복구, minimize/restore로 접기, native app 닫힘/stale handle 관리 및 rescue. private embedding·offscreen parking 금지. Mac/Windows 실제 일반 앱 2개 이상 테스트.
- 보조 Dock: 최소 native app enumeration/launch service를 이 단계에서 실제 구현하고 OS-native 앱 ID로 실제 launch, reorder. full launcher shell route (Stage 04에서 검색 및 원형 런처 확장).
- W09 공개 API 한계 검증, optional native shortcut fallback; unsupported reason. W10 normalized window layout snapshot/restore (기본 Context 없이도).
- 테스트: 두 모니터 서로 다른 scale, taskbar/Dock, 화면 negative coords, screen disconnect, lock, native fullscreen, focus race, key repeat, reduced motion, 30 cycles.

## 산출물
Mac/Win native adapter와 webview/NSPanel wrapper, real window scripts/test harness, screenshots/short clips, placement result log.
## 종료 게이트
W02~12 각 실제 앱/창 동작 양 OS 증거와 fallback, pin/ESC/restore/overlay hide 실측; Windows/Mac 미검증을 숨기지 않음.
- qa/FEATURE_TRACEABILITY.csv의 해당 ID를 IMPLEMENTATION_STATUS.md에 옮겨 macOS, Windows, mobile별 상태, 코드/테스트/evidence 경로 기입.
- 단위/통합 테스트 실제 실행하고 실패/미검증/권한·비용 blockers를 기록. 단순 목업 또는 컴파일만으로 native PASS 처리하지 말 것.
- 최소 완료 보고는 CLAUDE.md 템플릿 준수. Stage 02 완료 여부를 사용자에게 설명하고 승인/입력 필요 시 기다린다.
