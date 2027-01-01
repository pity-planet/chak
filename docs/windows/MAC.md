# 맥에서 이어 받기

## 0.6.6 · 음악과 설정

| 항목 | 공통 파일 | 맥에서 볼 곳 |
|---|---|---|
| 121~127, 130 | apps/desktop-host/src/{ambient_commands,commands}.rs, apps/desktop-ui/src/{Ambient,Music,settings/Songs,look/MusicGround,look/SongClock,look/Tune}.svelte, lib/api.ts, look/{covers,covers.test,ground,hues}.ts, settings/{index.ts,index.test.mjs} (UI 경로는 src 기준) | 바탕 3×종류 4, 색 저장, 이전 곡, 시계와 휠, 바늘, 카드 5단계, 연결→도구 순서 확인. player.rs와 backdrop.rs, ambient-scenes.mjs는 Windows 전용. |

## 0.6.6 · 검색 상단과 에어드롭 (128, 129)

공통 파일은 Cargo.toml, Cargo.lock, apps/desktop-host/tauri.conf.json, apps/desktop-ui/src 아래 Palette.svelte, lib/airdrop.ts, lib/airdrop.test.ts, settings/Iphone.svelte입니다. 맥에서 보기와 설정 단추의 크기와 간격, 좁은 창의 검색 칸을 확인하세요. 두 스위치와 준비 재시도는 Windows 전용입니다.

- 공용 화면은 ADR-041의 반지름을 `look/corner.json`에서 읽는다. Meter와 붙는 카드의 오목한 곡선, 떠 있는 카드의 네 모서리, 짧아진 단추 이름을 맥에서도 확인한다. 맥 글꼴은 시스템 글꼴을 따른다.

윈도우에서 바뀐 것 가운데 맥에 필요한 것만 모았습니다. 이 문서만 읽어도 시작할 수 있습니다. 자세한 내용은 [REPORT.md](REPORT.md)에 있습니다.

- 공용 `Palette.svelte`의 검색창 상단에 윈도우 전용 에어드롭 스위치를 추가했습니다.
- 윈도우 파일 링과 검색 결과에 ‘에어드롭으로 보내기’를 추가했습니다. 맥은 시스템 AirDrop을 씁니다.
- 윈도우에서 에어드롭 검색에 켜기와 끄기를 함께 표시하고 ‘항상 켜 두기’와 연속 수신 복구를 추가했습니다. 맥에서는 시스템 AirDrop을 씁니다. 맥 빌드와 검색창은 아직 확인하지 않았습니다.
- 공용 `Palette.svelte`, `settings/Iphone.svelte`, `lib/api.ts`, `lib/deeds.ts`에 Windows 에어드롭 대기와 Wi-Fi 복원 명령을 추가했다. 맥 검색창에서는 호출하지 않는다.
- 가지: `windows` (Pull Request 1). 맥에서 확인하기 전에는 `main`에 합치지 않습니다.
- `crates/platform-macos`는 윈도우에서 한 줄도 고치지 않았습니다.
- **윈도우 PC에서는 맥용으로 컴파일해 보지 못했습니다.** 빌드가 되는지부터 확인합니다.

## 바뀐 기록 (새것이 위)

공통 코드를 고칠 때마다 무엇을, 왜 바꿨고 맥에서 무엇을 볼지 적는다. 맥에서는 아직 아무것도 빌드하거나 확인하지 않았다.

### 0.6.5 (2026-12-31)

기기 넘어가기와 배치판의 약속은 아래쪽 ‘0.6.5 통합 전달’에 있다.

| 바뀐 것 | 어디에 | 맥에서 볼 것 |
|---|---|---|
| Dock에 **달력** 타일. 달력과 날씨를 누르면 Dock 위로 카드가 펼쳐진다 | `Shelf.svelte`, `shelf/tiles.ts` | **맥에도 적용된다.** 카드가 나오는 자리와 곡선(`bar.rs`), 자정에 날짜가 바뀌는지 |
| Dock의 **노래 제목과 앨범 그림**은 음악 카드를 펼치고, 재생 단추만 멈추고 튼다 | `Shelf.svelte`, `shelf/MediaCard.svelte` | **맥에도 적용된다.** |
| ‘배터리와 메모리’ 타일을 없애고 배터리와 메모리 둘로 나눈다 | `shelf/tiles.ts`, `bar.rs` | **맥에도 적용된다.** 이미 넣어 둔 Dock이 바르게 바뀌는지 |
| 음악 배경: 바탕이 움직이지 않고, 검정은 #000000, 앨범은 들은 순서, 나타나고 사라지는 모습 | `Ambient.svelte`, `look/Tune.svelte`, `ambient_commands.rs` | **맥에도 적용된다.** 곡이 바뀔 때와 켜고 끌 때 |
| 영상(유튜브 등)에는 음악 배경을 켜지 않는다 | 윈도우의 `player.rs`, 설정의 스위치 | 윈도우만. 맥은 음악 앱만 받으므로 그대로다 |
| **스크린샷은 찍으면 저절로 저장된다.** ‘완료’는 저장하고 닫는다. ‘폴더에서 보기’와 ‘삭제’ (ADR-037을 바꿈) | `Shot.svelte`, `shot.rs`, `shelf/ListCard.svelte` | **맥에도 적용된다.** Finder에서 파일을 고른 채 여는지, 저장 폴더 |
| ‘여는 방법’(밀기·닿기·클릭)을 고르는 부분을 떼어 냈다 | `settings/Opening.svelte`, `settings/Edges.svelte` | 맥의 가장자리 설정이 전과 같은지. 작업 표시줄은 윈도우만 |
| AI 사용량이 초기화되면 말풍선으로 알린다 | `Meter.svelte`, `spend.rs` | 맥에서 말풍선이 나오는 자리 |
| ‘오늘’의 아이폰 카드, 아이폰 알림 다시 연결 | `today/Cards.svelte` | 윈도우만 보인다 |
| 알림의 말투를 온전한 존댓말로 | 여러 곳 | 맥에만 있는 알림도 같은 말투로 |

### 0.6.4 (2026-12-30, 합친 코드는 가지 `windows-next`에 0.6.5로 들어온다)

| 바뀐 것 | 어디에 | 맥에서 볼 것 |
|---|---|---|
| **게임을 뺐다.** 모듈 9번은 비어 있고 저장된 자료와 DB 표는 그대로다 | `games/`, `module.rs`, `settings/index.ts` | **맥에도 적용된다.** 옛 설정이 있어도 앱이 켜지는지 |
| **뽀모도로를 타이머에서 떼어 냈다.** 집중 기록은 이어받는다 | `Pomodoro.svelte`, `focus.rs`, `Progress.svelte`, `today/Cards.svelte` | **맥에도 적용된다.** 옛 기록과 두 카드가 함께 도는지 |
| 타이머와 알람은 확인할 때까지 울린다. 1월에 ‘마우스로만 끄기’로 바뀐다(ISSUES 92) | `focus.rs`, `alarm.rs` | 되풀이 소리와 음량 키는 윈도우만. 맥의 소리는 따로 만든다 |
| **메모 목록**, 고정, 찾기, 30일 ‘최근 삭제’ | `Tile.svelte`, `today/Notes.svelte`, `today/NoteList.svelte`, `crates/storage` | **맥에도 적용된다.** 쓰던 메모가 그대로인지 |
| 모서리 반지름을 한 곳에서 읽는다. 글꼴 이름과 각진 모서리를 막는 시험 | `look/corner.json`, `look/design.test.mjs` | 맥은 시스템 글꼴을 따른다. ADR-041의 값과 같은지 |
| 첫인사는 글꼴로만, 배경 없이 | `Welcome.svelte` | 맥에서 보일지, 투명 창으로 되는지 정한다 |
| Slide Over의 그림을 하나로 | `Palette.svelte` 등 | **맥에도 적용된다.** |
| 세 AI의 사용량. 5시간과 주간을 늘 함께 보인다. Gemini는 `agy usage` | `Spend.svelte`, `crates/modules/spend` | 한도를 묻는 실행은 윈도우만. 맥은 같은 명령을 부르는 부분을 만든다 |
| 키 바꾸기 | 설정의 단축키 화면 | 윈도우만 |
| 다른 컴퓨터 조종은 Ctrl+Alt+마침표로 끝낸다 | `crates/modules/share` | 맥이 조종을 받거나 보낼 때 같은 키(⌃⌥.)를 쓴다 |

### 0.6.3 (2026-12-30)

| 바뀐 것 | 어디에 | 맥에서 볼 것 |
|---|---|---|
| 첫인사와 ‘둘러보기’. 써 본 기능은 목록에서 빠진다 | `Welcome.svelte`, `App.svelte`, `settings/General.svelte` | **맥에도 적용된다.** 이미 쓰던 사람에게 나오지 않는지 |
| 검색에서 고른 줄에 Slide Over 단추(⌥+Enter) | `Palette.svelte` | **맥에도 적용된다.** |
| 앱 안에서 업데이트 | `settings/Update.svelte` | 윈도우만. 맥에서는 숨긴다. 같은 방식을 쓰려면 서명 열쇠와 주소를 따로 둔다 |

### 메모 목록 (2026-12-30, ISSUES 80)

- 공통 메모 화면(`Tile.svelte`, `today/Notes.svelte`, 새 공용 목록 `today/NoteList.svelte`, 순수 도우미 `today/noteModel.ts`)에 목록 보기, 고정, 검색, 옆으로 밀기·우클릭 삭제, 30일 ‘최근 삭제’, 빈 메모 자동 정리, 새 메모 단축키(`Ctrl+N`, Mac `⌘N`)를 넣었다.
- 검색 창(`Palette.svelte`)에서도 메모 제목·내용·초성으로 찾아 해당 메모를 바로 연다.
- 저장소는 기존 `items` 테이블을 그대로 쓴다(스키마 변경 없음). 메모마다 바뀌지 않는 `id`, `createdAt`, `updatedAt`, `deletedAt`을 반환하고 `body.pinned`를 선택 항목으로 추가했다.
- 새 명령 `items.erase`(`onlyEmpty`/`onlyDeleted` 검사)와 `notes.clear_deleted`를 `focus.rs`, `windows.json`(`main`/`slide`), `lib/api.ts`, `lib/deeds.ts`에 추가했다. `items.list`에 선택 인자 `deleted?: boolean`이 추가됐다.
- Mac에서 볼 것: `crates/platform-macos`와 `bar.rs`는 고치지 않았다. Dock 메모 카드와 ‘오늘’ 메모 카드에서 왼쪽 위 목록 단추, `⌘N`, 고정, 옆으로 밀기·우클릭 메뉴, ‘최근 삭제’ 복구와 30일 자동 정리, 검색 창에서 메모 열기, 밝은·어두운 테마 표시를 확인한다.

### 0.6.2 (2026-12-30)

공통 화면은 바뀌지 않았다. `crates/modules/near`에 끝낼 때 다시 멈추게 하는 `settle`이 생겼다. 맥은 이 모듈을 쓰지 않는다.

### 0.6.1 (2026-12-29)
- 27 Windows 기본 캡처에 클릭과 Enter를 추가했다. 전체 화면 명령은 유지한다.
- 19 공통 iphone.set에 actual을 추가했다. Windows 설정에서 실물 크기로 돌아간다.
- 8, 11 Windows 도우미와 아이폰 설정에서 시험 중인 AX200을 안내한다.
- 24 Spend의 사용량 조회는 Windows에서만 켰다. 맥은 연결 단추를 쓴다.

| 바뀐 것 | 어디에 | 맥에서 볼 것 |
|---|---|---|
| 트랙패드에 자기 스위치(`on`, 기본 켜짐). 전에는 ‘트랙패드’ 화면의 스위치가 창 묶음 전체를 껐다 | `gestures.rs`, `Gestures.svelte`, `lib/api.ts` | **맥에도 적용된다.** 끄면 쓸기와 모서리만 멈추고 옆 패널은 그대로인지 |
| ‘트랙패드’, ‘화면 가장자리’, ‘링 메뉴’ 화면은 켜져 있을 때 묶음 스위치를 보이지 않는다(`own`) | `settings/index.ts` | **맥에도 적용된다.** 세 화면의 모양 |
| ‘설정 열기’ 단축키, 기본 ⌥⇧, (쉼표) | `hotkeys.rs` | **맥에도 적용된다.** 겹치는 키가 있으면 맥의 기본을 비운다 |
| 가장자리의 옆 패널, 모서리의 다이얼, 두 묶음이 처음부터 켜짐 | `slide.rs`, `app.rs`, `Home.svelte` | 윈도우만. 맥은 권한을 먼저 물어야 해서 그대로 두었다. 권한을 받은 뒤 켤지 정한다 |
| AI 사용량 단추가 처음부터 켜짐 | `spend.rs`, `app.rs`, `Home.svelte` | 윈도우만. 맥은 그대로다 |
| 기기 함께 쓰기의 연결이 5초마다 끊기던 것. 기다리는 시간을 읽는 소켓에 정한다(`Receiver::source`) | `crates/modules/share/src/link.rs`, `crates/modules/remote/src/wire.rs` | **맥에도 적용된다.** 가만히 두었을 때 연결이 그대로인지 |
| ‘이 컴퓨터를 조작하게 허용’을 ‘더 보기’ 밖으로 | `settings/Share.svelte` | 윈도우에서만 보이는 줄이다 |
| ‘옆 패널 열기’ 단축키, 메뉴, 링과 모서리가 항상 창 목록을 연다 | `hotkeys.rs`, `shell.rs`, `corners.rs` | **맥에도 적용된다.** 다른 화면을 보다가 눌렀을 때 |
| Codex 설치 안내와 다시 묻기 단추 | `Spend.svelte` | 윈도우에서만 나오는지, 맥의 카드가 전과 같은지 |
| 끝낼 때 아이폰 화면 보내기를 멈추게 함(아이폰 카메라가 까매지던 문제) | `crates/modules/near` | 맥은 이 모듈을 쓰지 않는다. 맥에서 아이폰 화면을 받는 기능이 있으면 같은 문제를 본다 |
| `module_decided`: 사용자가 켜거나 끈 적이 있는지 | `crates/storage` | 윈도우만 쓴다 |
| 음악 앱이 처음부터 연결됨, Spotify 추천 문구 | `ambient_commands.rs`, `Music.svelte` | 윈도우만. 맥의 음악 화면이 전과 같은지 |

## 1. 먼저 할 일

1. `windows` 가지를 받아 빌드하고 자동 시험을 돌립니다. 안 되면 아래 "함께 쓰는 파일"부터 봅니다.
2. `--demo`로 켜서 아래 표의 "맥에서 볼 것"을 눌러 봅니다.
3. 확인한 것과 고친 것을 이 문서에 적습니다.

## 2. 맥에 넣을 것

| 할 일 | 어디에 | 방법 |
|---|---|---|
| 링의 "다른 기기로 보내기" 단추 보이게 하기 | `Under.svelte`, `ring.rs`의 `peers` | 연결한 기기가 없으면 단추를 넣지 않습니다. 맥에서 왜 비어 있는지 보고, 연결 전에 어떻게 보일지 사용자와 정합니다. |
| 복사한 파일 주고받기 | `clipboard.rs`, `lib.rs` | 함수 셋만 없습니다. 코드 초안이 REPORT의 "Mac에서 할 일"에 있습니다. 컴파일해 보지 않은 코드입니다. |
| **마우스와 키보드로 다른 컴퓨터 조작 (사용자가 다시 요청함, 먼저 할 것)** | `share.rs`의 `impl Home`, `far` 모듈 | 받는 쪽은 `CGEvent`, 보내는 쪽은 `CGEventTap`입니다. 순서와 키 번호가 REPORT에 있습니다. 이것이 있어야 윈도우에서 맥을 조작할 수 있습니다. 반대 방향(맥에서 윈도우)은 맥의 Safari로 이미 됩니다. |
| 1MB가 넘는 달력 읽기 | `net.rs` | `fetch_long`을 넣습니다. |
| 로고 법칙 | 메뉴 막대, 설정 | 이름은 `.wildchak`, 전체 이름은 `yhk.wildchak`, 권리 표기는 `© 2026 yhk.`입니다. 앱 식별자와 키체인 이름은 바꾸지 않습니다. |

## 3. 함께 쓰는 파일에서 바뀐 것

전체 표는 REPORT의 "Mac에서 다시 시험할 공통 코드"입니다. 아래는 거기에 없던 것과, 나중에 또 바뀐 것입니다.

| 파일 | 바뀐 것 | 맥에서 볼 것 |
|---|---|---|
| `media_keys.rs` | 트랙패드 옆을 문지를 때 표시를 먼저 띄우고 그다음 음량·밝기를 바꿉니다. 소리 장치가 대답하지 않으면 전에 알던 값을 그대로 씁니다. | 옆 문지르기의 표시와 실제 값이 같은지, 소리 장치를 바꾼 뒤 음량 키 |
| `media_keys.rs`(음량) | 윈도우에서는 막대가 먼저 움직이고 음량은 뒤에서 모아 맞춥니다(`louder`). 맥은 전과 같은 길입니다. | 음량 키를 연달아 누를 때 막대가 밀리는지. 밀리면 같은 방법을 쓸 수 있습니다 |
| `alarm.rs`, `progress.rs`, `share.rs` | 알림에 "누르면 여는 명령" 자리(`open`)가 생겼습니다. 윈도우에서만 컴파일됩니다. | 알람과 알림이 전과 같은지 |
| `Note.svelte`, `Hud.svelte`, `Rim.svelte`, `Nub.svelte`, `Air.svelte`, `Meter.svelte` | 윈도우에서만 여는 화면입니다. 맥은 `platform-macos`가 직접 그립니다. | 없음 |
| `look/drop.ts`, `look/lamp.ts`, `look/meter.ts` | 맥의 물방울과 빛을 웹에서 그린 것입니다. 맥은 쓰지 않습니다. 맥의 모양을 바꾸면 여기도 같이 바꿔야 두 앱이 같아집니다. | 없음 |
| `look/Pix.svelte` | 종 아이콘(`bell`)을 더했습니다. | 없음 |
| `settings/General.svelte` | 로고, 이름, 저작권 줄이 생겼습니다. | 설정 › 일반 |
| `settings/Iphone.svelte`, `Taskbar.svelte`, `look/Frame.svelte` | 윈도우에만 있는 화면과 창 단추입니다. | 설정 목록과 검색에 "아이폰"과 "작업 표시줄"이 없는지 |
| `Palette.svelte` | 검색에 아이폰 연결과 알림이 나오고, 보기 방식에 "아이폰"이 생겼습니다. 윈도우에서만 나옵니다. | 보기 방식이 전처럼 넷인지, 검색에 아이폰이 나오지 않는지 |
| `hotkeys.rs`, `deeds.ts`, `api.ts`, `commands.rs` | 새 명령의 이름과 형식입니다. | 단축키 목록 |
| `Hotkeys.svelte`, `Dial.svelte` | "기능 키를 바로 받기"와 "Alt + 음량 키" 안내가 윈도우에서만 나옵니다. | 두 설정 화면이 전과 같은지 |
| `ambient_commands.rs` | 배경 화면 창에 그림자와 크기 조절을 끕니다. | 음악 배경화면 |
| `crates/modules/remote/src/host.rs` | 데모는 이 컴퓨터 안에서만 통신합니다(`start_for`). | 휴대폰 리모컨 연결 |
| `slide.rs`, `remote.rs`, `main.rs`, `commands.rs` | 옆 패널이 보이지 않은 채 키보드를 가져가지 않게 했습니다(윈도우만). QR을 만드는 함수를 다른 파일에서도 씁니다. 윈도우 전용 `pad` 명령이 늘었습니다. | 휴대폰 리모컨의 QR 코드 |
| `crates/modules/near`, `Cargo.toml` | 아이폰과 직접 통신하는 새 모듈입니다. 윈도우 쪽에서만 씁니다. 작업 공간 전체를 빌드하면 맥에서도 컴파일됩니다. | 전체 빌드가 되는지 |
| `Rim.svelte`, `windows.json`, `api.ts`의 `OverState` | 윈도우 Slide Over 손잡이에 담은 앱 목록과 ‘앱 추가’가 생겼습니다. 맥의 손잡이는 `platform-macos`의 `tab.rs`가 그립니다. | 맥에도 같은 목록을 넣을지 사용자와 정합니다 |
| `look/drop.ts`의 `hung`, `gestures.rs`, `Gestures.svelte`, `alarm.rs` | 모서리 둥글기를 따로 줄 수 있습니다(주지 않으면 전과 같음). 세 손가락 옆으로 쓸기(`aside`)와 `gestures.taken`이 늘었습니다. 맥에서는 꺼져 있고 보이지 않습니다. | 트랙패드 설정 화면과 저장된 값이 전과 같은지 |
| `Shelf.svelte`, `shelf/tiles.ts`, `bar.rs` | Dock에 배터리 단추(`battery`)가 따로 생겼습니다. CPU, 메모리, 배터리, 네트워크, 발열의 색을 흰색으로 맞추고 경고일 때만 색을 씁니다. | 배터리 단추를 넣고 빼기, 단추의 색 |
| `Tune.svelte`, `SongClock.svelte` | 음악 배경의 카드 화면은 움직이는 숫자만 그립니다(전에는 두 번 그림). | 카드 화면에서 숫자가 움직이는지 |
| `Palette.svelte`, `Slide.svelte` | 검색 위쪽에 설정 단추가 생겼습니다. 앱 목록은 `over.list`의 `adding`이 참일 때 Slide Over로 엽니다(윈도우만). | 설정 단추, 앱 목록에서 앱 열기 |
| `crates/modules/drop` | 에어드롭의 약속을 주고받는 새 모듈입니다. 윈도우에서만 씁니다. 실제 맥과 시험이 필요합니다: 맥에서 `BrowseAllInterfaces`를 켜고 윈도우의 설정 › 아이폰 › 에어드롭을 켠 뒤 서로 보이는지 봅니다. | 전체 빌드, 에어드롭 시험 |
| `look/dots.ts`, `Slide.svelte`, `api.ts` | 배터리의 작은 점 숫자(`small`)가 생겼습니다. 창 화면의 아이폰 줄과 `over.list`의 `kept`는 윈도우만 씁니다. | 창 화면에 아이폰 줄이 나오지 않는지, Dock 배터리 |
| `Cargo.toml`, `apps/air-helper` | 윈도우에서만 하는 일이 있는 새 프로그램입니다. 맥에서는 빈 프로그램으로 빌드됩니다. | 전체 빌드 |
| `crates/modules/drop` (`link.rs`, `pack.rs`), `api.ts`의 `AirDrop`, `deeds.ts` | 아이폰과 직접 주고받는 길과 요즘 아이폰의 압축 방식을 더했습니다. 명령 `airdrop.*`은 윈도우에만 있습니다. 맥은 시스템의 에어드롭을 그대로 씁니다. | 전체 빌드와 시험, 설정 화면이 그대로인지 |
| (진행 중) 에어드롭 중 인터넷 유지, 저장된 Wi-Fi 보존, 받은 파일 바로 보이기 | 대부분 윈도우 전용 코드입니다. 공통으로 바뀌는 것은 `api.ts`의 `AirDrop.net`입니다. 끝나면 이 줄을 고칩니다. | 전체 빌드 |
| `capabilities/main.json` | 윈도우 화면 이름이 늘었습니다. | 없음 |
| `apps/desktop-host/Cargo.toml`, `.gitattributes` | 시험 기능이 윈도우 쪽도 켭니다. 글꼴 파일은 줄바꿈을 바꾸지 않습니다. | 맥에서 `selftest` 빌드가 되는지 |

## 4. 맥에 옮길 만한 것

- 밝기가 1~2%씩 이어서 움직이는 것과 위쪽 가운데를 밀면 바로 검색을 입력하는 것은 **맥에 이미 있습니다**(사용자 확인, 2026-12-29). 옮길 필요가 없습니다.
- **이 컴퓨터를 아이패드에서 쓰기.** 윈도우는 `pad.rs`와 `pad.html`입니다. 페이지는 그대로 쓸 수 있고, 맥에서는 화면을 찍는 부분과 `CGEvent`로 누르는 부분만 새로 쓰면 됩니다. 맥에는 사이드카가 있어 필요한지 사용자에게 물어봅니다.
- 화면이 있는 제안은 [improvements](improvements/README.md)에 있습니다.

## 5. 맥에 필요 없는 것

아이폰 화면, 아이폰 알림, 작업 표시줄, 코파일럿 키는 윈도우만의 기능입니다. 맥에는 시스템의 iPhone 미러링과 알림이 있습니다.

## 6. 사용자가 정한 규칙

- 앱 이름과 식별자, `crates/platform-macos`는 윈도우 작업에서 바꾸지 않습니다.
- 두 앱의 모양과 흐름은 같아야 합니다. 맥이 기준입니다.
- 설정은 적고 쉬워야 합니다. 다른 사람도 쓰는 공개 앱입니다.
- 사진, 기록, 커밋에 사용자의 이름, 컴퓨터 이름, 메일, 파일 경로를 넣지 않습니다.


## 2026-12-29 아이폰 연결 준비

Windows 전용 설정에 PhoneSetup.svelte와 near.check, near.setup 계약을 추가했다. 공통 near의 image.rs에서 캐시 검사와 명시적 미리 받기를 지원하고 link.rs에서 이미지 오류를 구분한다. Mac에서는 이 명령을 호출하지 않는지, 기존 연결과 설정 검색이 그대로인지 확인한다.


## 2026-12-30 Windows 업데이트

설정의 일반 화면과 검색에 Windows 전용 업데이트 항목을 붙였다. 공통 drop과 share에는 설치 직전 파일 전송을 막는 잠금을 두었다. 맥에서는 설치 잠금을 잡지 않는다. 맥에서 일반 화면과 검색에 업데이트가 보이지 않는지, 파일을 주고받을 수 있는지 확인한다.

## 0.6.2 바뀐 기록 (2026-12-30)

- 다 share는 처음 조작 인사에서 응답 지원 확인. 구판은 기존 방식. 새 양쪽은 250ms 간격, 1초 제한. 맥 미확인.
- 마 app.status에 tourStart 추가. Windows 새 데이터만 자동 시작.
- 바 ol-near latency 추가. Present 반환 기준. 맥 미확인.
- 사 Windows near.setup hevc 인수 제거. 공통 UI 변경. 맥 미확인.
- 아 spend.get과 spend.probe Windows 계약 확장. https://geminicli.com/docs/get-started/ 및 google-gemini/gemini-cli packages/core/src/services/chatRecordingService.ts 참조. 맥 미확인.
- 자 Palette 단추와 ⌥↩. 맥 미확인.
- 차 ol-near live에 연결 손실 이벤트와 화면 시작 없는 정리 추가. Windows만 연결.


## 0.6.3 바뀐 기록 (2026-12-30)
- 1 재접속 정리를 settle(1회)로 통합. cargo check 및 ol-near 6개 통과. 실기 미확인.
- 39 손잡이와 창 상단에 연결 끊기 추가. WM_CLOSE 경로 사용. check 및 mirror 26개 통과, 7개 제외. 실기 미확인.
- 40·42·43 대기 안내, 미페어링과 인증 단계 오류에 시작 단추, 페어링 표시명 변경. 페어링 검증 거절만 재시작으로 안내. check 및 near 6개, 모의 준비 7개 통과. 실기 미확인.
- 30·31·36·37 첫인사 자동 종료와 빈 메뉴 제거, 검색 단추 키 처리, 사용량 단추 정리와 Gemini JSON 추가. check, spend 14개, Svelte 335파일 통과. 이후 Gemini CLI 토큰 합계를 설정과 Windows 사용량 표시에 함께 적용. 실제 로그인과 수치 대조 전. 실기 미확인.
- 38·33 손실이 계속되면 3구간마다 재평가. CHAK_TIMING=1에서 터치 전송 시간 추가, 세션별 프레임 초기화. check 및 near 6개, 약한 신호 1개 통과. 실측 보류. 실기 미확인.
- 20 시험 중, 기본 수동. 역방향과 끌기 중 압력 초기화, 응답 중단 감시, 전송 실패와 잠금에 복귀. check 및 push 4개 통과. 가장자리 파일 끌기는 제공하지 않음. 실기 미확인.
- 20 추가 검증. 허용 전 거절, 상대 종료와 무입력 복귀, 당시 복귀 키와 미지정 키 해제 순서를 모의 시험했다. 잠금·잠자기·강제 종료·망 단절·양쪽 동시 전환 실기 전까지 수동이 기본이다. 이미 위치를 고른 기기는 기존 설정을 따른다.
- 30·39·42 케이블 첫 안내에서 바로 시작. 중지 응답 대기 중 다시 열기 요청을 보존하고 손잡이가 가리키는 창이 아이폰인지 확인한다. 페어링 검증에서 PairVerifyFailed를 받은 경우만 해제로 안내한다. 기기 검색 자체가 안 되면 같은 Wi-Fi 확인을 제안한다.
- 36 Gemini는 로컬 CLI 기록의 선택 기간 토큰 수다. 한도 비율로 환산하지 않는다. 로그인 여부를 숫자 부재로 추측하지 않는다. 공식 한도 직접 조회와 세 서비스 로그인 뒤 자동 진행은 검증 전이다.
- 33 측정 절차. 승인된 시험 환경의 해당 프로세스에서만 CHAK_TIMING=1로 켜고 같은 화면과 배율에서 120프레임 이상 기록한다. 조립·디코딩·표시의 중앙값과 95백분위, 터치 전송 소요 시간(µs)을 비교한다. 표시 호출 반환 이후 실제 패널 지연과 기기 왕복은 별도 측정한다.
- 0.6.3 Windows 자동 검사. cargo fmt --all 및 형식 재검사, check, clippy --workspace --exclude ol-platform-macos --all-targets -- -D warnings 통과. 오프라인 작업 공간 시험 549개 통과, 실패 0, 기존 무시 21개. 자격 증명 쓰기와 실제 네트워크 열람 시험 2개 제외. 공유·원격 시험은 루프백으로 제한. 두 예제의 같은 출력명 measure 경고가 있다.
- UI build, build:remote, test 37파일 271개, check 335파일 오류·경고 0. Node 경로 검사 오류로 해당 명령에만 preserve-symlinks 및 preserve-symlinks-main 사용. 실행 교체·배포·실측은 하지 않았다.
- 실기 순서. 설정 창 전면과 기존 연결 → 양쪽 연결 끊기와 재열기·카메라 → 페어링 전·거절·재시작 → 보이는 화면과 숨긴 화면의 약한 신호 및 지연 → 입력 복귀 → 첫 안내·검색 → 세 사용량 카드.

## 0.6.4 (2026-12-30)

- 46 다른 컴퓨터에서는 Ctrl+Alt를 그대로 보내고 Ctrl+Alt+마침표(.)로 돌아온다. 숫자판 점도 받는다. 아이폰은 Ctrl+Alt를 쓴다. 연결 종료와 무응답 복귀 경로는 기존과 같다.
- 45 Windows 투명 창에서 Pretendard 첫인사와 앱 로고를 차례로 보인다. 마우스 입력은 통과한다. 이후 안내는 설정 창 모서리의 작은 카드로 보인다.
- 44 검색과 둘러보기, 모서리 동작에 열린 창 목록과 같은 Slide Over 그림을 쓴다.
- 47 상태 표시줄의 `rate_limits.five_hour`와 `rate_limits.seven_day`를 각각 읽는다. 카드와 화면 가장자리에서 값이 없는 항목을 걸러내던 탓에 줄이 사라졌다. Claude의 두 줄을 표시하고 누락된 줄에서 공식 사용량 페이지를 연다. 0%도 표시한다.
- Windows 오프라인 검사. fmt 및 재검사, clippy --workspace --exclude ol-platform-macos --all-targets -- -D warnings 통과. Rust 입력 7개, 한도 6개, 사용량 9개, 명령 필터 18개 통과. 실제 입력을 보내는 기존 시험 2개는 무시됐다. UI test 38파일 274개 통과, check 오류·경고 0개.
- 시험 범위는 모의 키 이벤트, 한도 JSON과 표시 데이터, 화면 코드와 창 권한이다. 앱을 실행하거나 교체하지 않았다. 실제 두 컴퓨터의 한글·숫자판·키 해제, 아이폰, 투명 창의 위치·클릭 통과·동작 줄이기, Slide Over 그림과 Claude 실측값은 실기 확인 전이다.

## 0.6.5 통합 전달 (2026-12-31)

- 공용 검색과 설정은 canDrive로 연결 여부와 상대의 마우스·키보드 지원을 확인한다. 화면 배치 검색은 Windows에서만 노출한다. 기기 배치와 iPad 입력의 Mac 상호 운용은 실기 확인 전이다.
- 사용량 한도 문구는 until과 on_day에서 완성한다. 표시할 때 어미를 다시 붙이지 않는다. Meter, Pomodoro, Face는 --ui-font를 따른다. Mac에서 날짜와 사용량 단추의 줄바꿈을 확인한다.
- 공용 모듈에서 음악 상태, 에어드롭 대기, 날씨, 아이폰 연결 정리, 화면 배치와 공유, 사용량, 타이머를 변경했다. 게임 화면과 설정은 삭제했다. 윈도우 시험 결과는 REPORT.md를 따른다. macOS 빌드와 기기 시험은 미검증이다.

### 공통 변경 파일 (windows-next 합치기 전 기준, 삭제 포함)

- apps/desktop-ui — ambient-black.mjs
- apps/desktop-ui/remote/src — link.ts
- apps/desktop-ui/src — Ambient.svelte, App.svelte, Challenge.svelte, Confirm.svelte, DockLook.svelte, Drop.svelte, Greeting.svelte, MenuBar.svelte, Meter.svelte, Music.svelte, Note.svelte, Now.svelte, Palette.svelte, Pip.svelte, Pomodoro.svelte, Progress.svelte, Quick.svelte, Recall.svelte, Shelf.svelte, Slide.svelte, Spend.svelte, Tile.svelte, Today.svelte, app.css, main.ts
- apps/desktop-ui/src/fonts — windows.css
- apps/desktop-ui/src/games — Chess.svelte, Drift.svelte, Games.svelte, Shower.svelte, Sketch.svelte, Solitaire.svelte, Trail.svelte, arcade.test.ts, chess.ts, drift.ts, games.test.ts, shared.ts, shower.ts, solitaire.ts, trail.ts
- apps/desktop-ui/src/lib — api.ts, deeds.ts, welcome.test.ts, share.test.ts
- apps/desktop-ui/src/look — Bar.svelte, Frame.svelte, Ground.svelte, Menu.svelte, Pill.svelte, Pix.svelte, Tune.svelte, cards.ts, corner.json, covers.test.ts, covers.ts, design.test.mjs, drop.ts, hues.ts, light.css, meter.test.ts, meter.ts
- apps/desktop-ui/src/settings — Board.svelte, Games.svelte, Hotkeys.svelte, Iphone.svelte, PhoneSetup.svelte, Remap.svelte, Share.svelte, index.ts
- apps/desktop-ui/src/shelf — Face.svelte, Forecast.svelte, ListCard.svelte, MediaCard.svelte, level.test.ts, level.ts, media.test.ts, tiles.ts
- apps/desktop-ui/src/today — Alarms.svelte, Cards.svelte, Gate.svelte, Line.svelte, NoteList.svelte, Notes.svelte, Timer.svelte, alarms.ts, day.ts, noteModel.test.ts, noteModel.ts, understand.test.ts, understand.ts, words.ts
- crates/core/src — module.rs, player.rs
- crates/modules/drop/src — idle.rs, lib.rs
- crates/modules/focus/src — weather.rs
- crates/modules/near/src — cable.rs, image.rs, latency.rs, link.rs, live.rs, pair.rs
- crates/modules/share/src — desk.rs, lib.rs, link.rs, tests.rs
- crates/modules/spend/src — gemini.rs, limits.rs
- crates/modules/timer/src — lib.rs

## 바뀐 기록 0.6.5 (2026-12-30)

- 106. 일반 창은 크기 변경을 따라 테두리를 옮기고 앱별로 크기를 저장합니다. 제목 표시줄에서 끌기 시작해 48 논리 픽셀을 넘겨 옮겼을 때만 분리합니다. 사용자 지정 제목 표시줄과 앱 최소 크기는 실제 창에서 확인해야 합니다.
- AI 사용량 단추와 Nub, Rim, Dock은 veil이 알려 주는 변을 따릅니다. 단추에서 벗어나면 포인터가 아직 위에 있는지 다시 확인합니다. 고정하거나 키보드로 단추에 초점을 둔 동안에는 접지 않습니다. 60Hz와 고주사율에서 프레임 시간과 틈은 측정하지 못했습니다.
- Windows 음악 배경화면은 첫 그림을 기다리고 재생이 끊기면 3초를 기다립니다. ‘재생 중에만 표시’를 끄면 일시 정지한 곡도 표시합니다. 브라우저 소리를 모두 음악으로 보는 설정은 기본으로 꺼져 있습니다. 영상 분류와 곡 기록, 배경 전환은 실제 앱에서 확인해야 합니다.
- 아이폰 알림 연결이 없으면 설정과 오늘에 다시 연결 버튼을 표시합니다. 연결 해제 알림과 시스템 알림 공유 거부 안내는 기기에서 확인해야 합니다. 알람과 사용량 안내 문장을 다듬었습니다.


- 50·20 코드를 고쳤습니다. 화면의 가로와 세로 길이를 Windows에서 받아 비율을 잡고, 값이 없으면 배율을 적용합니다. 화면 확인과 첫 안내, 세 대 사이의 이동을 연결했습니다. 파일은 가장자리에서 복사 표시가 뜰 때 놓으면 기존 전송 절차로 복사합니다. 원격 앱과 강제 종료·잠금 복귀를 실기에서 확인할 때까지 가장자리 이동은 시험 중이며 기본으로 꺼져 있습니다.
- 48·49 코드를 고쳤습니다. 검색은 상대가 알린 마우스와 키보드 허용 상태를 따릅니다. iPad는 이번 실행에서 직접 연결하며 화면과 카메라 통로는 열지 않습니다. iPadOS 27에서는 같은 모델과 이름을 확인하고 동의한 동안에만 글을 공유합니다. iPad는 파일을 받지 않습니다. 실제 페어링과 클립보드 왕복은 확인하지 못했습니다.
### macOS에서 구현할 통신 규약

- 공유 라이브러리의 기존 페어링과 인증을 사용합니다. 프레임과 키 교환은 `crates/modules/share/src/link.rs`의 greet와 수신 분기를 따르세요. 인증 뒤 D(0x44)에 JSON null을 보내면 조회합니다. 배치를 바꾸려면 [x,y]를 보냅니다. 받는 쪽은 부호를 모두 뒤집어 상대 위치로 저장합니다. 두 값은 각각 ±500000 이내입니다. I(0x49)에 null을 보내면 각 모니터에 번호를 2초 동안 표시하고 null로 답합니다.
- D의 응답은 `{screens:[{x,y,w,h,px,py,width,height,dpi}],pointer,keyboard,clipboard,files}`입니다. 마지막 네 값은 불리언이며 해당 상대에게 허용한 기능만 켭니다. 왼쪽 위가 원점이고 오른쪽과 아래가 양수입니다. x,y,w,h는 0.1mm 단위입니다. px,py,width,height는 기기 안의 정수 픽셀입니다. 화면은 1~32개이며 순서를 유지하세요. 검증과 맞닿은 구간 계산은 desk.rs의 valid, seam, interval, map을 그대로 씁니다. D를 모르면 한 화면으로 표시하고 가장자리 이동을 끕니다.
- H(0x48) 입력은 `crates/modules/share/src/lib.rs`의 Hand입니다. 최초에는 {"t":"media","m":0}을 보내고 허용하면 {"ok":true,"message":"desk2"}로 답합니다. 허용하지 않으면 ok를 false로 하고 message에 짧은 사유를 담습니다. 입력 권한은 양쪽에서 따로 확인합니다. desk1은 지정 화면 도착, edges1은 한 화면, pulse1은 생존 확인까지만 지원합니다. 응답을 확인할 수 없는 판은 입력을 시작하지 않습니다.
- {"t":"land","screen":0,"side":3,"along":32768}은 송신 화면의 오른쪽을 나가 수신 화면 0의 왼쪽 중앙에 놓는 예입니다. side 1~4는 왼쪽·위·오른쪽·아래입니다. along은 위나 왼쪽부터 0~65535입니다. 공통 길이에서 위치를 먼저 변환합니다. mouse의 b,x,y,w는 단추 비트, 상대 이동, 세로 휠입니다. keys의 k는 USB HID 8바이트, media의 m은 미디어 키입니다. 종료할 때 눌린 단추와 키를 모두 놓으세요.
- 250ms마다 {"t":"pulse"}를 보내며 수신 측은 매번 응답합니다. 1초 안에 응답이 없거나 권한을 거두거나 잠금·일시 정지·종료하면 양쪽 모두 입력을 돌려줍니다. desk2만 다른 변으로 나갈 때 다음 응답의 message에 `exit:<10진수>`를 씁니다. 값은 (화면 번호 << 24) | (방향 << 16) | along 입니다. 연결을 닫고 처음 조작한 컴퓨터가 자신의 배치판에서 다음 대상을 찾아 직접 인증합니다. 다른 컴퓨터의 권한을 물려받지 않습니다.
- 이 판의 Mac 구현은 별도입니다. 포인터와 키보드 조작을 구현하기 전에는 해당 기능을 꺼 두세요. 파일과 클립보드는 기존의 전송 동의와 페어링을 따릅니다. iPad의 Bluetooth HID와 텍스트 공유는 Windows에서만 켜집니다.


- 50·20 코드 고침. 끌기와 화살표로 기기별 화면을 옮기고 접한 구간만 쓴다. Windows 배율로 길이 추정. 구판은 한 화면으로 표시. 오프라인 check, 공유 22개와 Windows 109개 통과. 실제 mm 조회·화면 확인·처음 안내·세 기기 연속 이동은 할 일.

- 20 코드 고침. 권한 철회·상대 종료·무응답·통신 단절 루프백 시험과 잠금·일시 정지·공유 중단 판정 시험 추가. check, Windows·공유·호스트 286개 통과. 실기 복귀와 강제 종료는 미검증이라 시험 중·기본 꺼짐. 파일을 끌고 넘어가 놓기는 오작동 위험으로 보류.

- 49 코드 고침. 검색에서 연결한 Windows PC 한 대는 즉시 시작하고 여러 대는 최근 사용순으로 고른다. 종료와 연결 안내, 권한 목록을 고쳤다. 오프라인 check, Rust 286개, UI 274개, 타입 339파일 오류와 경고 0개. 실제 검색 창과 키보드 이동 미확인.

- wip-k 병합 · apps/desktop-ui/src/Spend.svelte에서 Windows의 Claude 누락 한도 안내와 Gemini·Antigravity CLI별 사용량 표시를 함께 유지했다.

## 2026-12-31 · Windows 크기와 음악 제어

| 항목 | 공통 약속과 Mac에서 이어 할 일 |
|---|---|
| 106 | 크기를 바꾸는 동안에는 창을 떼지 않는다. 안쪽 옆과 위아래, 안쪽 두 모서리는 앱이 받는다. 가운데 손잡이를 잡으면 카드를 움직인다. 놓을 때 실제 크기를 앱별로 저장하고 붙은 변을 맞춘다. iPhone은 제외한다. |
| 134 | 논리 단위로 기본/최소 너비는 오늘 432/384, 창 400/360, 앱 384/360, 프로젝트 448/384, 타이머 456/400, 뽀모도로 416/384, 복사 기록 408/360, 그 외 384/320. 타이머 고리 218, 뽀모도로 고리 162와 입력칸 54, 패널 안쪽 여백과 단추를 고려했다. slide.rs의 drawer가 기준이다. widths에 쪽별로 저장한다. 예전 width를 옮기고 화면이 작으면 화면 너비를 우선한다. 안쪽 변을 끌고 두 번 눌러 초기화한다. 떠 있는 카드에도 같은 최솟값을 쓴다. |
| 131 | Players.liked/like의 확인 결과를 쓴다. Windows의 spotify와 keeps는 각각 Spotify 좋아요와 기존 재생목록 지원 여부다. Windows에서 곡 전환과 카드 열기 때 읽고 누른 뒤 확인한다. 음악 기록을 켠 경우 SongEvent로 저장한다. media.archive의 favourites는 날짜를 넘어 마지막 상태가 켜진 곡이다. Mac에서는 기존 음악 앱 연동을 쓴다. |
| 132 | 음악 배경화면 prefs.remote는 기본 true다. Windows의 별도 입력 창은 바탕화면 아이콘을 피한다. Mac은 기존 장면의 누름 처리와 조화를 확인한다. |
| 133 | SlidePrefs.pushEffort는 1~5, 기본 3. 패널 누적 이동량은 18·30·46·70·100pt, 한 번에 인정하는 양은 각 값의 24/46이다. 두 번째 밀기의 휴지는 110ms로 둔다. 다른 기기는 배치판의 힘과 패널 값 + 12 중 큰 값을 쓴다. Mac push.rs는 이번에 수정하지 않았다. |
| 그 밖의 공통 파일 | `apps/desktop-host/src/windows.json`(ambient 창에 `ambient.set`, `surface.show` 권한), `look/Pix.svelte`(하트 그림), `settings/Opening.svelte`(미는 감도), `settings/Taskbar.svelte`(이름을 EdgePick으로), `shelf/MediaCard.svelte`(좋아요). 맥에서 ambient 창의 권한과 음악 카드의 하트를 본다. |

공통 파일
- `apps/desktop-host/src/ambient_commands.rs`
- `apps/desktop-host/src/slide.rs`
- `apps/desktop-host/src/window_commands.rs`
- `apps/desktop-ui/src/Ambient.svelte`
- `apps/desktop-ui/src/Music.svelte`
- `apps/desktop-ui/src/Shelf.svelte`
- `apps/desktop-ui/src/Slide.svelte`
- `apps/desktop-ui/src/lib/api.ts`
- `apps/desktop-ui/src/look/Pix.svelte`
- `apps/desktop-ui/src/look/Tune.svelte`
- `apps/desktop-ui/src/settings/Opening.svelte`
- `apps/desktop-ui/src/settings/Songs.svelte`
- `apps/desktop-ui/src/settings/Taskbar.svelte`
- `apps/desktop-ui/src/shelf/MediaCard.svelte`
- `crates/storage/src/lib.rs`

- apps/desktop-ui/src/settings/Taskbar.svelte에서 선택 컴포넌트 이름을 EdgePick으로 바꿔 TypeScript Pick과의 충돌을 해소했습니다.


## 0.6.7 · 서랍, 메모와 Dock 달력

- 공통 버전 파일은 Cargo.toml, Cargo.lock, apps/desktop-host/tauri.conf.json입니다.
- apps/desktop-host/src/slide.rs의 drawer는 최소·기본·최대 논리 너비를 돌려줍니다. Windows에서 제한과 저장값 보정에 씁니다.
- apps/desktop-host/src/bar.rs는 두 Dock 배치 모두 week와 calendar를 먼저 나온 자리에 calendar 하나로 읽습니다. apps/desktop-ui/src/shelf/tiles.ts에서 이번 주 항목을 뺐고 apps/desktop-ui/src/Shelf.svelte는 남는 폭에 따라 7일과 날짜 하나를 전환합니다. 기존 달력 펼치기 명령을 씁니다.
- apps/desktop-ui/src/today/Cards.svelte는 실제 그리드 너비에 맞춰 열 수를 정합니다. apps/desktop-ui/src/today/NoteList.svelte는 메모 한 줄에 44px 이상을 확보하고 민 거리만큼 삭제 영역을 보여 줍니다.
- apps/desktop-ui/drawer-edge.mjs는 Windows용 Edge 시험입니다. Mac에서는 저장된 두 배치 전환과 드래그 순서, WebKit에서 zoom과 메모 밀기, 설정 창의 넓은 오늘 화면 확인이 남았습니다.

### 0.6.7 음악 배경 추가분

- apps/desktop-ui/src/look/Tune.svelte, apps/desktop-ui/src/look/covers.test.ts, apps/desktop-ui/src/look/covers.ts — 3fd1a94의 Glass와 계절 색, 크기에 맞춘 다섯 장 부채꼴, 큰 제목의 difference 합성. 설정 막대 제거. 장식 슬롯은 재생 순서에서 제외.
- apps/desktop-ui/src/Music.svelte, apps/desktop-ui/src/look/MusicGround.svelte — 선택 상태 글자색에 --on-selected 사용. Mac 계절 설정 노출 유지.
- apps/desktop-ui/src/Ambient.svelte, apps/desktop-ui/src/lib/api.ts — 바탕 선택 입력 제거. Windows 아이콘 영역 이벤트를 받으면 리모컨 위치 재계산.
- apps/desktop-host/src/ambient_commands.rs — 최근 그림 12개를 메모리에서만 재사용. Windows 전용 큐와 바탕 아이콘 처리에는 cfg(windows) 적용.
- apps/desktop-ui/ambient-scenes.mjs — 카드 외곽, 겹치는 제목, 재생 순서와 장식 카드 구분 시험. Windows Edge 전용. Mac 실기 미확인.

## 0.6.8 · 아이폰 화면과 에어드롭

- 공통 파일 `apps/desktop-ui/src/settings/index.ts`도 바뀌었다(설정 검색의 낱말). 맥의 설정 검색에서 나오는 항목을 본다.

- 공통 버전 파일은 Cargo.toml, Cargo.lock, apps/desktop-host/tauri.conf.json입니다. 워크스페이스와 앱 버전을 0.6.8로 올렸습니다.
- apps/desktop-ui/src/settings/Iphone.svelte에서 화면 열기와 선택한 기기 조작을 나눴습니다. Windows의 iphone.drive 명령과 PC 복귀 단축키가 들어 있어 맥에서 병합할 때 플랫폼 분기를 확인하세요. 같은 파일의 에어드롭 재시도는 airdrop.air를 호출합니다.
- apps/desktop-ui/src/lib/api.ts의 AirDrop에 선택 필드 reason을 추가했습니다. Windows 도우미가 보내는 한국어 안내입니다. 맥에서는 이 필드를 생략할 수 있습니다.
- Windows 전용 변경은 apps/desktop-host/src/{windows.json,iphone_win.rs,airdrop_win.rs}, apps/air-helper/src/{card.rs,wlan.rs}입니다. 맥 동작은 확인하지 않았습니다.
