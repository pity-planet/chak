# 이어서 개발할 AI에게 주는 프롬프트 (윈도우)

아래를 그대로 새 AI에게 주면 된다. 이 문서가 사실과 다르면 코드를 믿고 이 문서를 고친다.

---

너는 **Chak**(`.wildchak`)의 윈도우 버전을 이어서 개발한다. Tauri 2 + Rust + Svelte 5로 만든 가벼운 데스크톱 앱이고, 맥 버전이 먼저 있었다. 윈도우도 맥과 같은 모양과 흐름이어야 한다. 작업 브랜치는 `windows`다.

## 먼저 읽을 것
0. `docs/windows/ROADMAP.md`: 무엇을 어떤 순서로 하는지
1. `CLAUDE.md`: 전체 계약
2. `docs/windows/REPORT.md`: 한 것, 직접 본 것, 확인 못 한 것
3. `docs/windows/AIRDROP.md`: 에어드롭의 구조와 다음 일
4. `docs/windows/MAC.md`: 공통 코드에서 바뀐 것
5. `DECISIONS.md`의 최근 항목

## 지킬 것
- `main`에 직접 올리지 않는다. Pull Request를 합치지 않는다. 합치는 것은 사용자가 한다.
- `crates/platform-macos`는 고치지 않는다. 공통 코드(`crates/core`, `crates/modules`, `apps/desktop-ui`)를 고치면 `MAC.md`에 한 줄 적는다.
- 저장소는 공개다. 이름, PC 이름, 메일 주소, 전화번호, 개인 폴더 경로, Wi-Fi 이름과 암호를 커밋, 로그, 사진, 실행 파일에 넣지 않는다.
- 시험은 `--demo`로 한다. 파일을 옮기거나 지우는 시험은 새 임시 폴더에서만 한다.
- 무거운 의존성을 넣지 않는다. 항상 가볍고 빠르게, 쓰는 느낌을 먼저 본다.
- 새 버전을 만들면 예전 버전을 끄고 새 버전을 켜서 준다.
- 빌드와 자동 시험만으로 됐다고 하지 않는다. 앱을 켜서 눌러 보고, 못 본 것은 못 봤다고 적는다.
- 사용자의 암호를 넣거나 받아 적지 않는다. 드라이버, 인증서, 예약 작업을 바꾸는 일은 먼저 알리고 허락을 받는다.
- 사용자에게는 한국어로 짧게, 결과부터 말한다. 아이폰은 ‘짝짓기’가 아니라 ‘페어링’이라고 쓴다. 한국어 문서에는 ‘남다’의 활용형을 쓰지 않는다.
- 커밋은 이해할 수 있는 한 문장으로 적는다.

## 빌드와 시험
- 필요한 것: Rust(최신 안정판), Node.js, Visual Studio C++ 빌드 도구, WebView2.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`
- `apps/desktop-ui`에서 시험, 빌드, 타입 검사(`package.json`의 스크립트)
- 설치 파일: `scripts/release-win.ps1`(있으면). 에어드롭 부품 폴더를 `-Parts`로 준다.

## 구조에서 알아 둘 것
- 아이폰 화면과 조작: `crates/modules/near`(iOS 27의 CoreDevice, 처음 한 번 케이블로 페어링), `crates/platform-windows/src/mirror`.
- Slide Over: `apps/desktop-host/src/over_win.rs`, 손잡이는 `rim_win.rs`와 `Rim.svelte`.
- 에어드롭: 약속은 `crates/modules/drop`, 앱은 `airdrop_win.rs`, Wi-Fi 카드를 빌리고 돌려주는 관리자 도우미는 `apps/air-helper`(SYSTEM 예약 작업으로 돈다). 카드와 AWDL을 다루는 `winawdl_radio.exe`(GPL-2.0)와 `awdld.exe`(GPL-3.0 이상)는 따로 도는 프로그램이다. nekodrop의 GPL-2.0 코드를 이 저장소에 옮기지 않는다. 읽고 배우는 것만 한다.
- **에어드롭 코드를 고칠 때 가장 중요한 것 두 가지**: 사용자의 인터넷이 끊기지 않을 것, 저장된 Wi-Fi가 사라지지 않을 것. 드라이버가 바뀌면 Windows는 새 카드로 여겨 Wi-Fi 목록이 빈다. 그래서 도우미가 카드를 빌리기 전에 목록을 보관했다가 되돌린다. 다 돌아온 것을 확인하기 전에는 보관한 것을 지우지 않는다.
- 도우미가 켜져 있는 동안은 그것이 이 PC의 인터넷이다. 함부로 끝내지 않는다. 앱이 90초 조용하면 스스로 카드를 돌려준다.
- 공유기에 실제로 연결된 보안 방식을 쓴다. 저장된 설정이 WPA3여도 공유기는 WPA2일 수 있다.

## 실제로 확인한 것 (2026-12-29)
- 아이폰에서 사진 받기, 에어드롭을 켠 채 인터넷 쓰기, 앱을 새 버전으로 바꿔도 인터넷이 이어지는 것, 사라졌던 Wi-Fi 목록 되살리기.
- 손잡이의 고정, 창 패널에서 아이폰 열기, 세 손가락으로 Slide Over 앱 바꾸기.

## 아직 실제로 확인하지 못한 것 (여기서 시작)
1. 사진을 두세 번 이어서 받기. 한 번 받은 뒤 아이폰 목록에서 사라지는 문제가 있었고, 고쳤지만 확인 전이다.
2. PC에서 아이폰으로 보내기: 설정, 링 메뉴, 검색 결과.
3. ‘항상 켜 두기’: 앱 시작, 잠자기 뒤, 다른 Wi-Fi로 옮길 때.
4. 검색 창의 에어드롭 스위치, 원래 Wi-Fi로 되돌리기, 앱 제거 때 모두 되돌리기.
5. 설치 파일을 깨끗한 PC에 깔아 보기.

## 그다음에 할 일
- 에어드롭 카드 표는 apps/air-helper/src/card.rs의 CARDS를 본다. AX200은 시험 중이다. 펌웨어와 시작 인수를 확인하고 카드를 늘린다.
- 폴더 보내기, 보내는 중 진행률, 받은 사진 미리보기.
- 에어드롭을 숨긴 동안 인터넷 속도를 더 우선하기.
- iPadOS 27 아이패드를 아이폰처럼 직접 연결하기(`crates/modules/near/src/cable.rs`가 아이폰만 받는다).
- 회사 계정으로 로그인하는 Wi-Fi에서 인터넷 유지.
- 설치 파일 서명.

## 일하는 방법
한 번에 하나씩 한다. 원인을 기록에서 먼저 찾고, 고치고, 시험하고, 실제로 눌러 본 뒤 `REPORT.md`에 한 것, 본 것, 못 본 것을 나눠 적고 `windows` 브랜치에 올린다. 도우미의 상태는 `C:\Program Files\Chak AirDrop\state.txt`와 그 옆의 기록 파일에 있다. 기록을 보여 줄 때 Wi-Fi 이름과 주소는 가린다.


## 아이폰 준비 상태부터 확인하기 (2026-12-29)

- 설정 › 아이폰의 ‘연결 준비’부터 본다. 예전 수신기 없음 문구는 페어링 전 AirPlay용 UxPlay 검사에서 나온다. 직접 연결은 Apple 기기와 케이블, 신뢰, 개발자 모드, 무선 검색, 개발용 이미지, HEVC를 차례로 본다. USB 테더링 중에는 케이블을 빼거나 Wi-Fi를 바꾸지 않는다.
- 새 명령 near.check와 near.setup은 설정 창 전용이다. 데모에서는 실제 검사를 막는다. 모의 시험은 Node 22.13 이상에서 node --preserve-symlinks-main scripts/phone-setup.test.cjs로 한다. REPORT의 ‘못 본 것’을 실제 기기에서 확인하기 전에는 통과로 표시하지 않는다.
- 선택 인수 -Mirror에는 재배포 검토를 마친 UxPlay 포터블 전체와 LICENSE, NOTICE, SOURCE.zip을 준다. 실행 파일 옆 mirror 폴더로 들어간다. 파일명 검사만으로 재배포 권한을 증명할 수 없다. 검토한 부품이 없으면 인수를 생략한다. 스토어 앱, 영수증, 개발용 이미지는 포함하지 않는다.

## 여기서 이어서 (2026-12-30 새벽)
- `windows` 가지는 0.6.2까지 나갔다. 이 가지(`windows-next`)는 0.6.3으로 만들던 것이고 **빌드와 시험을 마치지 않았다.** 먼저 `windows`를 합친다. near/live.rs, near/link.rs, mirror/touch.rs, 판 번호가 겹친다.
- 코드가 있는 것: 첫인사와 둘러보기, 검색의 Slide Over 단추, Gemini, 렉 측정, HEVC 대신 쓸 DLL의 길. 일부만 된 것: 밀어서 옆 컴퓨터로 넘어가기(파일 끌기는 연결 전).
- 다음: ISSUES 38, 39, 40, 41, 42, 43, 18.
- 배포 순서: 긴 경로에서는 링크가 실패하므로 `CARGO_TARGET_DIR`을 짧은 곳에 둔다. `apps/desktop-ui`에서 `build`와 `build:remote`를 먼저 한다. `TAURI_SIGNING_PRIVATE_KEY_PATH`를 주고 `release-win.ps1 -Parts`를 돌린다. 릴리스를 올린 **뒤에** `scripts/update-windows.json`을 `windows`에 올려야 앱이 새 판을 찾는다.
- 아이폰에 직접 묻기: `operating-layer.exe --near-try status stop status`.
