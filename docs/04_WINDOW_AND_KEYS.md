# 창 관리 · Slide Over · OS 키 매핑 (핵심 구현 계약)

## 공통 용어
"Slide Over"는 앱 자체 패널이 다른 작업 창 위에 잠깐 나타나고 필요하면 고정/독립 창이 되는 기능이다. **추가로 사용자가 지정한 기존 앱의 실제 창도 엣지에서 호출하는 Slide Over 모드(W12)**를 구현한다. 다른 프로그램을 패널 안에 강제로 embed하거나 OS 셸을 교체하지 않는다. "PiP"는 이 앱의 작은 정보 창을 의미하며 다른 앱의 화면을 무단 캡처하지 않는다. 일반 앱의 실제 창 조절은 별도 WindowManager를 구현한다.

## 창 모드 (W01~W12)
| ID | 사용자 기능 | 구현 계약 / 검증 |
|---|---|---|
| W01 | 전역 호출 + menu bar/tray | 로그인 시 플래그 선택; 충돌 감지 가능한 global hotkeys; 화면이 없는 idle tray/menu; 메뉴: 열기/모듈/권한/일시중지/종료 |
| W02 | Slide Over | 좌우 엣지/키보드 호출, 작업영역에 도킹, 320~640 width, resize, drag, Esc, focus restore, app switch/pin 규칙 |
| W03 | 분리/팝오버/플로팅 | 카드 detach 독립 창, 다시 attach, 작은 quick panel, 배경 클릭 닫기, 위치·모드 상태 저장 |
| W04 | Pin & PiP | opt-in 항상 위, 최소 크기/스크롤/close, taskbar/Dock clutter 없음, 특정 앱/전체화면 위 표시 설정(지원 가능한 경우); pin 해제 |
| W05 | 윈도우 스냅/정렬 | 현재 일반 앱 창의 좌/우 절반, 네 사분면, thirds, 중앙/최대화 복원, 단축키/프리뷰/마우스 드롭; 원래 geometry 기억 |
| W06 | 숨겨진 보조 Dock & Launcher | 모니터 상대 위치, 즐겨찾기 drag reorder, 실제 앱 열기/활성화, 전체 앱 런처, 자동 숨김 |
| W07 | 창 전환·목록 | 현재 모니터/가상 데스크톱의 실제 윈도우를 enumerator로 표시, 키보드/검색, 포커스·최소화 상태 확인, 선택 열기 |
| W08 | 멀티 모니터 | active pointer/focused/설정 monitor, 음수 좌표·스케일·작업영역, 연결 해제 fallback 및 이동 |
| W09 | 가상 데스크톱/Spaces | 이전/다음 데스크톱 제어 및 상태 가능한 범위; 실패는 오류. 임의 Private API 금지, OS native shortcut 옵트인 폴백 또는 사용자가 직접 전환하도록 제공 |
| W10 | 레이아웃 Save/Restore | 일반 창 geometry 및 앱 identifiers, display role/normalized bounds, 앱 재실행·활성화 후 위치, 파일/URL 복원은 Context 연계; OS 지원외 상태는 부분 성공 |
| W11 | 창 utility | 현재 창 maximize/restore, minimize, close(유저 intent), always-on-top은 우리 창에 우선 제공, 제3자 topmost는 공개·지원 API로만/별도 토글; 창 메뉴/고정 단축키/충돌 해제 |

| W12 | 기존 앱의 실제 창 Slide Over | 창 선택/등록, 좌우 edge recall, 해당 실제 OS 창을 좁은 보조 창으로 복원/리사이즈/이동, 해당 창이 닫히거나 비활성화된 경우 정상 복구, pin은 공개 지원 범위. 임의 offscreen 이동으로 창 분실 금지 |

### W12 — 외부 앱 창 Slide Over 상세
- Finder/Explorer, 메모/채팅/계산기/브라우저 등 **사용자가 선택한 실제 일반 앱 창**을 엣지 슬롯에 등록 가능. native window manager가 기존 window handle과 process/app ID를 검증한다. 프로그램의 UI를 우리 앱 안에 복제/embed/capture하지 않는다.
- 초기 original bounds/monitor/topmost/minimized state and app window identity를 snapshot하고 복구 액션을 항상 tray/settings/단축키에서 제공. 여러 창을 등록할 수 있고 엣지 슬롯은 사용자가 선택; 앱 종료 시 stale slot 표시 및 재연결 선택.
- 호출 시 해당 창을 실제로 기존 화면 위 활성화/작업영역 우측(또는 좌측) 폭으로 resize/position; 앱 자체 최소 크기 존중. 가능 시 짧은 native geometry animation, 미지원이면 즉시 배치 + 가이드 highlight. Pin은 공개 API로 안전히 지원하는 경우만.
- 접기/돌려놓기: 사용자 설정에 따라 minimize 또는 원래 bounds/position 복귀, 강제 offscreen parking 및 프로세스 종료 금지. 숨긴 외부 창은 언제든 OS native task switcher에서도 접근 가능. 창 close/quit/OS 잠금/권한 철회 시 변경 가능한 것 원복하고 restore warning 남김. 다른 사용자의 창이나 관리자/secure/full-screen exclusive 창 강제 접근 금지.
- Mac AX/NSWorkspace 후보·Windows Win32/UIA 후보 실제 조작 시험. 앱의 자체 최소 폭/미지원 topmost/Spaces 제약은 정확한 상태 표시하고 일반 snap/restore 폴백. W02 자체 패널은 항상 독립 동작.
- 시험: 두 일반 앱 각각 지정→호출/접기→다시 호출→원래 bounds 복구. 멀티 모니터/앱 close/relaunch/권한 철회/사용자 직접 이동/종료/강제 crash 후 복구 명령 검증. 제3자 앱 topmost 불가를 성공처럼 표시 금지.

### 호출 및 창 생명주기
1. 등록된 단축키(예: Shift+Alt+Space, 사용자 변경 가능. Mac은 Option/Win Alt; 기본 충돌 검사)/트레이/edge trigger.
2. 현재 foreground window와 active monitor를 snapshot. 기본 panel passive. OS native wrapper로 transparent decorationless window 생성 또는 reuse.
3. work area 좌표계에 따른 위치/크기 적용; panel 오픈 애니메이션. active search route만 focus 요청, hover 경로는 활성 앱 포커스 훔치지 않는다.
4. 클릭/키보드로 액션 수행 → 결과 확인 후 정책에 따라 유지/닫기. draggable handle과 content interaction 분리, click-through는 투명 영역에만 설정.
5. 닫힐 때 애니메이션 종료 후 실제 hide, WebView RAF suspend; 최초 호출 때 저장한 유효 foreground window에 focus 복귀. 호출 위치와 사용자가 그사이 전환한 앱 존중. 닫힌 창에 작업 계속 실행하지 않는다(사용자가 큐에 올린 background job 예외).
6. 종료/크래시 복구: hooks deregister, timer 종료, edge hit area 제거, 변경했던 창 topmost 원복, 임시 파일 정리.
7. screen lock / secure desktop / 로그인·권한 다이얼로그 / full-screen exclusive에서는 기본 중지. OS 보안 창 위로 강제하지 않음.

### 스냅 & 레이아웃 좌표
정규화 bounds (x,y,w,h 생활 영역 대비 0~1) + physical pixel rect + scale + stable monitor ID + role. UI DPI 논리 좌표와 OS adapter physical/logical 변환 분리. macOS 좌표 방향, Windows per-monitor DPI, taskbar/Dock/menu bar inset 검증. snap preview에는 실효 rect와 경계, 적용 성공/부분/거부를 반환. 앱 최소/최대 크기/고정/전체화면/권한으로 제한 시 무리해 강제하지 않음.
- macOS: 애플리케이션/window enumerate 및 Accessibility AXUIElement 읽기/검증 후 허용 속성 설정 후보. 창 자체용 AppKit NSPanel/NSWindow levels, collectionBehavior, active Space 적용은 OS 버전별 검증. AX 권한 없으면 own windows만. private SkyLight 등 사용 금지.
- Windows: EnumWindows, foreground/PID, DWM bounds, MonitorFromWindow/GetMonitorInfo, SetWindowPos/ShowWindow, per-monitor DPI awareness 후보. 다른 권한 수준/UAC/전체화면 예외. 가상 데스크톱 manager 공개 인터페이스는 창과 데스크톱 연결 중심; 활성 전환 API라고 가정 금지. 사용자 승인 native keystroke 또는 대체 UI로 검증.
- 창 규칙은 장치별 저장, 레이아웃과 앱 논리 ID만 선택 동기화. Mac/Win 사이에 실제 HWND/AX 핸들을 전달하지 않음.

### 단축키 기본 제안 (사용자 변경; OS 충돌 시 등록 금지)
| 기능 | 예시 |
|---|---|
| Command Palette | Alt/Option + Shift + Space |
| Slide Over | Alt/Option + Shift + O |
| 보조 Dock | Alt/Option + Shift + D |
| Drop Ring | Alt/Option + Shift + F |
| 창 왼쪽/오른쪽 | Alt/Option + Shift + Left/Right |
| 이전 상태 복원 | Alt/Option + Shift + R |
| focus toggle | Alt/Option + Shift + P |
키가 해당 OS 기능/IME/타 앱과 충돌할 수 있어 초기 기본값은 검증 가능한 것만 등록. capture UI에서 중복 체크, 원복, 개별 비활성화. 키 로그 수집 금지.

## K01 macOS Finder 단일 Backspace → 휴지통 이동
**사용자 요청 그대로:** Finder에서 파일을 선택한 상태에서 수정키 없는 물리 Backspace(Apple 키보드에 Delete ↤라고 표시될 수 있음)를 한번 누르면 선택 파일이 휴지통으로 이동. Cmd+Backspace를 일일이 누르지 않아도 된다. 반드시 복구 가능 경로만; 영구 삭제가 아니다.

### 안전 게이트 (전부 참일 때만 키를 소비)
- 기능이 설정에서 명시적으로 ON (전역 키 변경 설명과 테스트 버튼). OFF/Pause일 때 이벤트에 손대지 않는다.
- frontmost app bundle identifier가 Finder. 운영체제 focus state 및 PID window가 일치. Finder가 활성 파일 탐색 창에서 item list/grid의 선택 항목 존재를 AX로 확실히 식별(또는 검증된 구체적인 Finder selection 조회). 쿼리는 캐시 사용하되 stale이면 pass-through.
- AXFocusedUIElement/role, editing mode 및 ancestors가 텍스트/검색/이름 변경/다이얼로그가 아님을 확인. 보기 모드(아이콘·목록·열·갤러리)와 다중 선택 각각 시험. Finder Desktop/Trash 창, 외부/네트워크/읽기전용/클라우드 placeholder 등 휴지통 가능 여부 불명확하면 기본 **동작 안 함**, 사용자에게 설명.
- 수정키 none; keydown 1회, auto-repeat 무시. 실제 Backspace keycode만; forward delete나 Option/Cmd/Control combinations 무변경. IME 또는 secure input에서 동작 안 함.
- OS capability + 접근성/입력 모니터링 등의 필요한 권한이 실제 승인됨. 권한 부족/AX query 실패/포커스 변경/불확실한 상태 즉시 원래 이벤트 전달.
### 구현 전략
- macOS 공식 Quartz CGEvent tap으로 필요한 키 이벤트만 관찰/처리 후보. 키 훅 콜백은 최소 동작, 파일 I/O·외부 네트워크 호출 금지. OS 버전별 Accessibility 권한 체크, 이벤트 탭 비활성화 복구(안전한 실패).
- 정확히 gate를 통과하면 Finder의 일반 Move to Trash 동작을 호출(검증된 AX menu action 또는 Finder에만 제한한 표준 단축키 전달). 합성 이벤트 재진입 flag, 키 반복/더블 이동 방지. 임의 경로 추정 직접 삭제 금지.
- Finder 자체 확인 다이얼로그가 나타나는 경우 그대로 보여준다. 대상의 휴지통 이동 가능성이 확인되지 않으면 아무것도 삭제하지 않고 기본 키를 그대로 전달/설명. 절대로 rm/unlink/permanent delete로 폴백하지 않는다.
- 여러 파일이면 선택 수/이동 결과를 확인, 가능한 경우 기존 Finder Undo 사용 안내. 실패/부분 결과에 이유. 원본 파일 이름을 일반 로그에 남기지 않음.
- 권한 요청 화면: 이 기능이 왜 필요하고 어떤 컨텍스트에서만 키를 바꾸는지, 언제든 끄는 버튼, 테스트 임시 폴더(샘플 생성·복구).
- K01/K02 테스트: 임시 파일 1/다중, 목록/아이콘/열, 검색 텍스트 Backspace 원문자 삭제, 리네임 텍스트 삭제, IME, 빈 선택, Finder 아닌 앱, Trash, read-only, focus race, 반복 키, 수정키, permission revoke, pause, 종료 후 순정 동작. 삭제된 파일은 휴지통에서 실제 복구 검증.

## K03 Windows Explorer 일관성 옵션
Explorer 기본 Backspace가 이전 위치 탐색일 수 있으므로 **사용자 선택 옵션**, 기본 OFF. 사용자가 원하면 Explorer의 실제 파일 선택 시 해당 항목을 Recycle Bin으로 보내는 동작으로 변환. UI Automation과 foreground/PID/식별된 focused list/selection 검증. WH_KEYBOARD_LL 등 공식 키 훅을 검증된 범위에서만 사용. 다른 앱·검색·주소표시줄·리네임/IME/권한 팝업/휴지통 비지원 대상/네트워크·이동식에서 원 키 동작 유지.
Windows 기본 Delete 및 Shift+Delete를 변경하지 않는다. 표준 Explorer Recycle 동작 후보는 실제 파일이 복구 가능한 환경에서만 사용. OS 확인창 유지. 감시/키로깅/관리자 실행을 요구하지 않는다.
