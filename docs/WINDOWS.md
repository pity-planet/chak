# Windows에서 이어서 개발하기

이 문서는 Windows PC의 Claude(또는 사람)가 처음 읽는 인수인계입니다. Mac 쪽 작업은 다른 PC의 다른 세션에서 하고, 두 세션은 이 저장소로만 이야기를 주고받습니다.

## Mac 세션이 먼저 볼 것
Windows에서 고친 내용은 `windows` 브랜치와 Pull Request 1번에 있습니다. 합치기 전에 `docs/windows/REPORT.md`의 ‘Mac에서 다시 시험할 공통 코드’ 표를 차례로 시험하세요. Windows에서 공통 코드를 고칠 때마다 그 표에 적습니다.

## 지금 상태
- 앱은 Tauri 2 + Rust + Svelte 5입니다. Mac에서는 매일 쓰는 상태입니다.
- Windows에서도 켜지고 ‘순서’의 6번까지 실제로 확인했습니다. 무엇을 봤고 무엇을 못 봤는지는 `docs/windows/REPORT.md`에 있습니다.
- 이름은 Chak으로 정했지만 앱 안의 이름과 식별자는 아직 `Operating Layer`, `local.operatinglayer.desktop`입니다. 여기서 바꾸지 마세요. Mac 권한이 풀리므로 한 번에 바꿉니다.
- Windows에 아직 없는 기능과 이유는 `crates/platform-windows/src/lib.rs`의 `UNAVAILABLE`에 있습니다. 트랙패드 제스처와 위젯 Dock이 큰 것입니다. 오른쪽 버튼 링은 이 목록에 없지만 마우스를 듣는 코드가 Mac에만 있으니 직접 확인하세요.

## 최근에 바뀐 것 (0.4.3~0.6.0)
- 공통 코드: 음악 배경화면의 장면(글래스, 색, 카드, 픽셀), 바탕(검정, 흰색), 노래 이름(크게, 카드, 없음)을 고를 수 있습니다. 화면 쪽 코드는 `apps/desktop-ui/src/look`에 있습니다.
- `PlatformAdapter`에 `make_way`가 생겼습니다. 기본은 아무 일도 하지 않습니다. `Track.year`는 Windows에서 비어 있습니다.
- Mac의 Slide Over에서 고친 문제들입니다. `over_win.rs`에도 같은 것이 있는지 5번에서 확인하세요.
  - 불러낸 직후에 넣으면 앱이 스스로 다시 나타난다.
  - 넣은 창의 앱을 OS가 앞으로 가져올 때, 부르지 않았는데 저절로 나온다.
  - 넣은 뒤 키보드가 원래 쓰던 앱으로 돌아가지 않는다.
  - 다른 창이나 이 앱의 설정 창을 가볍게 누르면 테두리가 깜빡인다. 전체 화면 앱 위에서도 확인한다.
- 앱이 대신 누른 단축키는 보조 키를 꼭 놓아야 합니다. Mac에서 Control이 눌린 채로 남은 적이 있습니다. `SendInput`으로 Win, Ctrl을 누르는 곳을 확인하세요.
- 음량을 0으로 내리면 음소거도 켜지게 했습니다. Windows는 직접 확인해야 합니다.
- 0.5.0에 파일 찾기와 저장 공간이 생겼습니다. 공통 코드는 `crates/modules/find`(화면: `Palette.svelte`, `settings/Storage.svelte`)입니다. `PlatformAdapter`에 `disk`, `open_trash`, `sees_whole_disk`가 생겼고 Windows 쪽은 타입 검사만 했습니다. 확인할 것: 폴더 수정 시각으로 바뀐 것을 찾는지(NTFS), `disk`와 휴지통 열기, 크기가 실제 할당 크기가 아니라 파일 길이인 점, `Rules`와 `others`의 Windows 제외 폴더. 파일 열기는 지원하지 않아 탐색기에서 위치만 보여 줍니다.
- 0.6.0에 기기 함께 쓰기가 생겼습니다. 공통 코드는 `crates/modules/share`와 `apps/desktop-host/src/share.rs`(화면: `settings/Share.svelte`)입니다. Windows에서 확인할 것: 처음 켤 때 방화벽 허용 창(TCP와 UDP 47627), `clipboard.rs`의 그림 읽기와 쓰기(`PNG`, `CF_DIB`), 잠자기에서 깬 뒤 다시 연결, 탐색기에서 파일을 오른쪽 클릭했을 때 ‘보내기’에 연결한 기기 이름이 나오고 여러 파일이 한 번에 가는지(`sendto.rs`; Windows 11은 ‘추가 옵션 표시’ 안에 있음), 다운로드 폴더에 저장. 시험은 `tests/platform/macos/share.sh`처럼 앱 두 개를 `OL_SHARE_PORT`, `OL_SHARE_NAME`으로 나눠 켜서 먼저 하고, 맥과의 실제 연결은 PC 주인과 함께 합니다.

## 규칙
- `CLAUDE.md`가 최상위 규칙입니다. 특히 실제로 확인하지 않은 것을 됐다고 하지 않습니다.
- 시험은 항상 `--demo`로 합니다. 따로 저장하므로 실제 기록을 건드리지 않습니다. 파일을 옮기거나 지우는 시험은 새로 만든 임시 폴더에서만 합니다.
- PC를 쓰는 사람의 실제 파일, 창 내용, 계정은 시험에 쓰지 않습니다. 저장소에 올리는 사진과 로그에 이름, 경로, 창 제목이 보이지 않게 합니다.
- `windows` 브랜치에서 일하고, 끝나면 `main`으로 Pull Request를 엽니다. `main`에 바로 올리지 않습니다.
- `crates/platform-macos`는 고치지 않습니다. 공통 코드를 고쳤으면 PR에 적어 Mac에서 다시 시험하게 합니다.

## 가져오기
저장소는 비공개입니다. PC 주인이 GitHub에 직접 로그인합니다.

```powershell
winget install --id GitHub.cli
gh auth login
gh repo clone pity-planet/chak
cd chak
git switch -c windows
```

## 준비
필요한 것: Windows 11 x64, Git, Rust(rustup), Node.js 26, Visual Studio Build Tools의 C++ 작업. WebView2는 Windows 11에 들어 있습니다. 설치 전에 PC 주인에게 무엇을 설치하는지 말하고 허락받으세요.

```powershell
winget install --id Git.Git
winget install --id Rustlang.Rustup
winget install --id OpenJS.NodeJS
winget install --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

`scripts/*.sh`는 Mac용입니다. Windows에서는 아래 명령을 직접 씁니다.

```powershell
cd apps\desktop-ui; npm ci; npm run check; npm test; npm run build; npm run build:remote; cd ..\..
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd apps\desktop-host; ..\desktop-ui\node_modules\.bin\tauri.cmd build --bundles nsis; cd ..\..
.\target\release\operating-layer.exe --demo
```

설치 파일은 `target\release\bundle\nsis`에 생깁니다.

- `build:remote`를 빼면 `dist-remote`가 없어 Rust 빌드가 멈춥니다(휴대폰 리모컨 화면).
- 저장소를 놓은 폴더의 경로가 길면(약 170자 이상) `npm run check`가 `lib.d.ts does not exist`로 멈춥니다. 윈도우의 260자 제한 때문이고 코드 오류가 아닙니다. `C:\src\chak`처럼 짧은 곳에 두세요.

## 순서
앞의 것이 되어야 다음으로 갑니다. 막히면 그 자리에서 고칩니다.
1. 빌드와 자동 시험이 통과한다.
2. 앱이 켜지고, 알림 영역에 아이콘이 있고, 설정 창이 열리고 깨끗이 꺼진다.
3. 단축키: 검색(Ctrl+Shift+Space), 옆 패널(Alt+Shift+P), 오늘(Alt+Shift+T), F1.
4. 창 배치와 되돌리기. 배율이 125%, 150%일 때와 화면이 둘일 때 위치가 맞는다.
5. **Slide Over**: 메모장으로 시험. 넣기, 꺼내기, 앱이 강제로 꺼진 뒤 창이 제자리로 돌아오는지. 위 ‘최근에 바뀐 것’의 문제도 함께 본다.
6. 음량과 밝기, 음악 표시와 조절, 스크린샷, 파일 변환, 복사 기록.
7. 탐색기에서 Backspace로 휴지통 보내기: 임시 폴더의 시험용 파일로만.
8. 트랙패드 제스처: 정밀 터치패드의 원시 입력(Raw Input, HID)으로 만들 수 있는지 조사하고, 만들기 전에 방법을 적어 둔다.

## 결과 남기기
`docs/windows/REPORT.md`에 날짜, Windows 버전, 무엇을 했고 무엇을 봤는지 적습니다. `qa/FEATURE_TRACEABILITY.csv`의 Windows 칸은 실제로 확인한 것만 PASS로 바꿉니다. `IMPLEMENTATION_STATUS.md`에 나오는 `EVIDENCE/`는 Mac 화면 사진이 들어 있어 저장소에 올리지 않았습니다.

## 첫 메시지
```text
docs/WINDOWS.md와 CLAUDE.md를 읽고, windows 브랜치를 만들어 ‘순서’ 1번부터 진행해 줘.
필요한 프로그램은 무엇을 설치하는지 먼저 알려 주고 설치해. 확인한 것과 못 한 것을 구분해서
docs/windows/REPORT.md에 남기고, 한 단계가 끝날 때마다 커밋해서 올려 줘.
```
