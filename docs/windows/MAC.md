# 맥에서 이어 받기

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
