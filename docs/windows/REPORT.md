# Windows 실행 보고

- 환경: Windows 11 Pro for Workstations(빌드 26200) x64, 8스레드, 메모리 32GB, 화면 한 대(2880×1800, 배율 200%, 작업 표시줄 자동 숨김)
- 도구: Rust 1.100.1, Node.js 26.12.1, Visual Studio Build Tools 2022, WebView2 159
- 시작한 코드: `main`의 0.6.0
- 시험은 모두 `--demo`로 했고, 창은 시험용으로 만든 것만 썼습니다.

## Mac에서 다시 시험할 공통 코드

| 파일 | 바뀐 것 | Mac에서 볼 것 |
|---|---|---|
| `apps/desktop-host/src/shell.rs` | 메뉴 막대 아이콘을 만드는 함수를 나눴습니다. Mac은 전과 같은 검은 그림을 씁니다. | 메뉴 막대 아이콘이 밝은 막대와 어두운 막대에서 전처럼 보이는지 |
| `names.rs`, `find.rs`, `shot.rs`, `operator/src/tests.rs`, `selftest.rs` | 시험 코드만 바뀌었습니다. | 자동 시험 통과 |

## 1. 빌드와 자동 시험 (2026-12-28)

### 한 것
- 화면 코드: 타입 검사 312개 파일 오류 0, 자동 시험 256개 통과, 빌드 통과.
- Rust: `cargo clippy --workspace --all-targets --locked -- -D warnings` 통과.
- Rust 자동 시험: 처음에는 381개 통과, 4개 실패. 고친 뒤 실패한 묶음(`ol-find`, `ol-operator`, `operating-layer`)이 모두 통과.

### 고친 것
실패한 네 개는 제품 오류가 아니라 시험이 Mac 값을 전제로 한 경우였습니다. 제품 코드는 바꾸지 않았습니다.

| 파일 | 내용 |
|---|---|
| `crates/modules/find/src/names.rs` | 시험이 폴더의 수정 시각을 바꿀 때 Windows용 옵션으로 엽니다. |
| `crates/modules/operator/src/tests.rs` | Mac 샌드박스 시험을 Mac 쪽에서만 돌립니다. Windows에서는 앱이 프로그램 실행 자체를 거절합니다. |
| `apps/desktop-host/src/find.rs` | 폴더 구분 기호(`\`)를 맞춰 비교합니다. |
| `apps/desktop-host/src/shot.rs` | 그림의 인치당 점 수를 Windows는 96으로 비교합니다. |

### 알게 된 것
- `npm run build:remote`가 문서의 명령에 빠져 있어 Rust 빌드가 멈췄습니다. `docs/WINDOWS.md`에 넣었습니다.
- 저장소 경로가 길면 화면 타입 검사가 260자 제한에 걸립니다. 짧은 경로에 복사해 검사했습니다.
- NTFS에서도 폴더 수정 시각으로 바뀐 폴더만 다시 읽는 동작이 자동 시험에서 맞게 나왔습니다.
- `selftest` 기능은 Windows에서 빌드되지 않았습니다. Mac 전용 시험 두 개를 `selftest.rs`에서 구분했습니다.

## 2. 켜기, 알림 영역, 설정 창, 종료 (2026-12-28)

### 직접 본 것
- `--demo`로 켜지고 멈추지 않습니다. 켠 직후 메모리는 20MB입니다.
- 알림 영역에 아이콘이 있고, 오른쪽 클릭 메뉴가 한글로 제대로 나옵니다. Windows 11은 새 아이콘을 ‘숨겨진 아이콘’ 안에 넣습니다.
- 메뉴의 ‘설정…’으로 설정 창이 열리고, X로 닫고 다시 열 수 있습니다. 설정의 모든 화면을 차례로 열었고 화면 오류는 없었습니다.
- 메뉴의 ‘종료’로 프로세스가 끝나고 WebView2 프로세스도 모두 사라집니다.

### 고친 것
- 아이콘이 검은색이라 어두운 작업 표시줄에서 거의 보이지 않았습니다. 작업 표시줄이 어두우면 흰색으로 그리고, 테마를 바꾸면 따라 바뀌게 했습니다(`crates/platform-windows/src/taskbar.rs`, `apps/desktop-host/src/shell.rs`). 어두운 작업 표시줄에서 흰 아이콘을 직접 봤습니다.

### 확인 못 한 것
- 밝은 작업 표시줄에서의 아이콘과, 켜 둔 채 테마를 바꿀 때의 변화(사용자의 테마 설정을 바꿔야 해서 하지 않았습니다).
- 로그인할 때 자동으로 열기(데모 모드에서는 막혀 있습니다).
