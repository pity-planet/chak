# 0.7.0 이어서 볼 곳 (2026-12-31)

0.6.5 원인 · 음악 판정보다 브라우저 예외가 앞섰고 카드는 표지 목록을 좌우 교대로 놓았으며 휠은 배경 효과와 함께 꺼졌다.
- 121 · 영상 제외 및 저장 직전 재확인 시험 통과. system 기록은 출처 미상으로 정리 불가. 실제 브라우저 판별은 crates/platform-windows/src/player.rs:34, apps/desktop-host/src/ambient_commands.rs:587.
- 122 · A→B→C→B 순서와 화면 쌓임 시험 통과. 실제 이전 곡은 apps/desktop-host/src/ambient_commands.rs:159.
- 123 · 바탕과 종류 12조합 픽셀·제목 대비 통과. 실기 색 저장은 apps/desktop-ui/src/look/MusicGround.svelte:16.
- 124 · 점 시계와 양끝 시간 적용. 시각 변경과 긴 곡은 apps/desktop-ui/src/look/SongClock.svelte:35.
- 125 · 5초 회전 측정 완료. 전체 가림과 끌기는 apps/desktop-ui/src/Ambient.svelte:49, 73.
- 126 · 세 바탕 주황 바늘 시험 통과. 실기 확인은 apps/desktop-ui/src/look/Tune.svelte:79.
- 127 · 5단계 간격 시험 통과. 좁은 화면 확인은 apps/desktop-ui/src/look/Tune.svelte:167.
- 130 · 연결을 도구 위로 옮기고 호스트 대조 통과. 맥 확인은 apps/desktop-ui/src/settings/index.ts:28.

- 128 · 0.6.6 TAP 드라이버 선택과 실패 장치 정리, 순서 시험 통과. 관리자 설치 실패 후 재시도 확인은 apps/air-helper/src/tap.rs:152, 209, 270과 apps/desktop-ui/src/settings/Iphone.svelte:28에서 이어 갑니다.
- 129 · 0.6.6 검색 상단 단추와 에어드롭 단일 동작 적용, 검색 시험 통과. 좁은 창과 키보드 확인은 apps/desktop-ui/src/Palette.svelte:248, 414, 478에서 이어 갑니다.
- 50·20 배치와 세 기기 이동 코드를 연결했습니다. 실제 화면과 복귀 조건을 확인하세요. apps/desktop-host/src/share_board.rs:84, share.rs:1078
- 20 파일은 가장자리에서 복사 표시가 뜰 때 놓으면 기존 전송으로 보냅니다. 원격 폴더 지정은 지원하지 않습니다. crates/platform-windows/src/catch.rs:80
- 49 검색의 조종 단추와 최근 기기 선택을 연결했습니다. 키보드로 시작과 복귀를 확인하세요. apps/desktop-ui/src/Palette.svelte:115
- 48 iPad 입력과 글 공유를 연결했습니다. 실제 페어링과 돌아오는 변을 확인하세요. apps/desktop-host/src/share_tablet.rs:106
- Mac 송수신 규약을 적었습니다. Mac 구현과 상호 운용 확인이 남았습니다. docs/windows/MAC.md:185
- 106 제목 표시줄과 크기 변경을 구별합니다. 재시작과 최소 크기를 확인하세요. apps/desktop-host/src/over_win.rs:406
- Meter가 보이는 변을 따르고 포인터 이탈을 다시 확인합니다. 고정과 60Hz 이상 측정이 남았습니다. apps/desktop-ui/src/Meter.svelte:133
- 배경 전환과 음악 분류를 연결했습니다. 곡 순서와 영상 재생 중 보관함을 확인하세요. apps/desktop-host/src/ambient_commands.rs:781, crates/platform-windows/src/player.rs:34
- 아이폰 알림 재연결과 안내 문장을 고쳤습니다. 실제 해제 알림이 한 번만 오는지 확인하세요. apps/desktop-host/src/iphone_win.rs:707
- 후속 Rust 시험 48개 통과, 입력 장치 시험 2개 제외. 전체 검증은 외부 스크립트에서 진행하세요. 앞선 294개와 UI 274개는 이전 작업 기록입니다.
- 111 저장 단추·폴더 열기·오류 설명·기본 꺼짐 ‘찍으면 바로 저장’ 추가. shot::tests 12개 통과(시험용 빈 웹 자산 목록). 실제 창·구역·전체 선택과 그린 뒤 저장은 Windows에서 확인 필요. apps/desktop-ui/src/Shot.svelte:258, apps/desktop-host/src/shot_win.rs:78, shot.rs:673.
- 112 최대화 즉시 표시·전체 화면 300ms 대기·숨은 포인터 제외·맨 위 표시 구현. veil::tests 6개 통과. 영상·게임·다중 모니터와 다른 가장자리 기능을 함께 켠 동작은 실기 확인 필요. crates/platform-windows/src/veil.rs:371,384,593.
- 111·93 링과 검색을 단축키와 같은 촬영 경로에 연결하고 패널·카드 노출 유지. 실제 포커스 복귀와 연속 촬영 확인 필요. apps/desktop-host/src/shot_win.rs:40, ring.rs:295.
- 111 자동 저장 기본 켜기, 편집 교체·완료·삭제·다시 저장 적용. 임시 PNG 시험 통과. 실제 사진 폴더 권한 오류와 휴지통 확인 필요. apps/desktop-host/src/shot.rs:448, apps/desktop-ui/src/Shot.svelte:254.
- 113 Dock 두 목록과 저장 카드에 폴더에서 보기 적용. 파일 타일은 첫 파일의 상위 폴더 사용. 탐색기와 Finder에서 선택·누락 안내 확인 필요. apps/desktop-host/src/bar_win.rs:860, bar.rs:837, shot.rs:421.
- 118 사용량 단추와 Slide Over 손잡이에 작업 표시줄의 전체 화면 판정 적용. veil 시험 7개 통과. 다중 화면에서 고정·포인터 숨김·복귀 확인 필요. crates/platform-windows/src/veil.rs:398, apps/desktop-host/src/meter_win.rs:119, rim_win.rs:178.
- 120 Chak 자동 숨김 작업 표시줄에 공용 Push·Nub와 여는 방법 설정 연결, 관련 단위 시험 13개 통과. 남음 Windows 실기에서 Rim·Meter·붙인 타일 우선, 연속 밀기, 전체 화면·메뉴·다중 화면과 설정 동기화 확인. crates/platform-windows/src/push.rs:245, veil.rs:439, apps/desktop-host/src/slide_win.rs:502, apps/desktop-ui/src/settings/Taskbar.svelte:28.
- Meter ?? ?? ??? ?? ?? ??? ?????. ?? ? ??? ??. apps/desktop-host/src/meter_win.rs:145
- ?? ? ?? ??? ?? ???? ??????. ?? ?? ??. apps/desktop-host/src/shot_win.rs:70
- share.tablet? shot.auto? ??????. ?? ?? ??. apps/desktop-host/src/windows.json:214
- ??? ??? ?? ??? ?????. ?? ?? ?? ??. apps/desktop-ui/src/Meter.svelte:99
- ? ?? ???? ?? ??? ??? ?????. ?? ?? ??. crates/platform-windows/src/push.rs:226
- ??? ?? ?? ??? ?? ?? ?? ? ?? ??? ??????. ?? ?? ??. crates/platform-windows/src/veil.rs:406
- ?? ?? ??? ?????. ?? ??? ?? ?????? ??. docs/windows/NEXT.md:1

- veil.rs:701 화면별 상태 삽입 후 unwrap 제거, 오프라인 시험 8개 통과. 외부 Clippy 확인 예정. crates/platform-windows/src/veil.rs:701
- slide 권한표에서 shot.folder 제거 및 정렬, 창별 권한 시험 1개 통과. 외부 통합 검사 예정. apps/desktop-host/src/windows.json:405
106·134 | Slide Over 기본 테두리 통과와 이동·크기 보호, 쪽별 서랍 너비 저장·초기화 구현. 시험 4개 통과. 실창 재부착·최소 크기와 배율 확인은 over_win.rs:419, slide_win.rs:446.
131 | player/library.rs:54 UIA와 ambient_commands.rs:634 확인 뒤 기록, 카드·타일 연결. 기록 판정 시험 1개 통과. 실제 Spotify 접근성 이름·동작 미확인. 다음은 Tune.svelte:111 리모컨.
132 | Tune.svelte:112와 backdrop/remote.rs:55에 리모컨·아이콘 제외 영역, 설정 연결. 이전 설정 시험 1개 통과. 실제 Explorer 가림·클릭 미확인. 다음 push.rs:74.
133 | push.rs:76 미는 감도 5단계·다른 기기 하한과 Opening.svelte:8 설정 연결. push 시험 포함 8개 통과. 실제 가장자리 연결별 입력은 미확인.

131 보완 | settings/Songs.svelte:60과 storage/src/lib.rs:567에 곡별 마지막 상태로 즐겨찾기 표시. 저장·취소 시험 1개 통과. 실기 확인은 player/library.rs:54, backdrop/remote.rs:60, over_win.rs:420 순서.
권한 | ambient.set·surface.show 추가, 오프라인 권한 시험 통과. 남은 외부 검증은 apps/desktop-host/src/windows.json:506, apps/desktop-ui/src/Ambient.svelte:111 참고.
글꼴 | SongClock·Tune·Opening에 공통 글꼴 적용, 오프라인 글꼴 시험 통과. 남은 외부 검증은 apps/desktop-ui/src/look/design.test.mjs:17 참고.
작업 표시줄 | Pick 이름 충돌 수정, 오프라인 타입 검사 통과. 전체 검증은 외부 스크립트에서 진행. apps/desktop-ui/src/settings/Taskbar.svelte:18 참고.

## 0.6.7 · 2026-12-31
- 136 7쪽×3 및 타이머 5·분리 3 Edge 넘침 0건. 실제 양쪽 드래그·DPI 이동 대기. slide_win.rs:129, slide.rs:245, Cards.svelte:190
- 135 첫 배치·손잡이 수정. 앱 자체 하한까지 축소·놓기·다시 열기 대기. over_win.rs:96, rim_win.rs:77
- 139 Edge 긴 메모 40개·밀기 통과. 실제 저장 메모 확인 대기. today/NoteList.svelte:225
- 144 기존 배치 통합과 7일·날짜 및 클릭 시험 통과. 실제 달력 펼치기 대기. bar_win.rs:1047, Shelf.svelte:257
- 137 PE·INF·ID·선택 수정. Claude의 x64 교체 및 설치 확인 대기. scripts/release-win.ps1:19, setup.rs:104, tap.rs:146

- 138 UIA 재생 줄·최소화·재조회·읽기 전용 상태, Spotify 시험 2개 통과. 실제 단추와 지연 확인은 crates/platform-windows/src/player/library.rs:71.
- 140 바탕 선택 막대 제거, 아이콘 좌표와 장면 요소를 피해 배치. 실제 바탕화면은 Ambient.svelte:171, remote.rs:97.
- 141 기존 Glass와 줄무늬 복원. 실기 재질 비교는 Tune.svelte:44.
- 142 부채꼴과 세션 앨범 보충, 앞뒤 이동 시험 통과. 실제 대기열 매칭은 ambient_commands.rs:466, library.rs:125.
- 145 WebView2 선택색 #fff/#111 확인. 다른 테마는 MusicGround.svelte:43.
- 계절 효과 봄·겨울 WebView2 픽셀 확인. 여름·가을은 Tune.svelte:44.
- 143 WebView2 검정·흰색·컬러의 바탕과 앨범 위 글자 픽셀 반전 확인. 긴 제목은 Tune.svelte:275.

- PE 오프셋 unwrap 제거, tap_machine 통과. 외부 Clippy 확인 대기 — apps/air-helper/src/setup.rs:105
- INF UTF-16 변환에 as_chunks 적용. 외부 Clippy 확인 대기 — apps/air-helper/src/setup.rs:120
- ambient 미사용 권한 2개 제거, 권한 시험 3개 통과. 외부 통합 확인 대기 — apps/desktop-host/src/windows.json:505
- 달력 narrow 조건을 class 배열로 변경. 외부 Svelte 경고 확인 대기 — apps/desktop-ui/src/Shelf.svelte:349
- 147 · 0.6.8 화면 열기와 입력 조작 분리, 아이패드 선택 시험 통과. 실기기에서 Slide Over·단축키·수신기 확인 → apps/desktop-host/src/iphone_win.rs:188,623, apps/desktop-ui/src/settings/Iphone.svelte:121. 남은 작업 148의 실기 확인.
- 148 · 0.6.8 저장 실패와 재연결 시간 초과 구분, 설정에서 다시 시도, 프로필 판정 시험 통과. 실제 실패 단계와 복원 여부 미확인 → apps/air-helper/src/card.rs:478,576, wlan.rs:190, apps/desktop-host/src/airdrop_win.rs:188.
- 149 · Prefs 초기화 수정. 링크 오류 LNK1104로 시험 미실행, 외부 스크립트에서 짧은 target 경로로 screen_with_tablet_selected와 Clippy 확인 필요 → apps/desktop-host/src/iphone_win.rs:202.
- 150 · 아이폰 화면 열기 버튼과 설정 색인 이름 통일, 기존 검색어 유지. 해당 시험 통과, 남은 작업 없음 → apps/desktop-ui/src/settings/index.ts:113.
