# 릴리즈, 실제 테스트 및 문서 근거

## 대상
초기 제안: 지원 SDK/라이브러리 확인 후 macOS 13+ (arm64/x64 가능 여부 확인) 및 Windows 11 x64 (ARM64 검증 후 지원); Windows 10은 유지보수/보안·WebView 호환을 별도 결정. 버전 확정은 Stage 00 ADR에서. 한 OS에서 두 OS installer 검증 불가. 실제 OS 2종 테스트 필수.
모바일 iOS/Android는 controller 테스트 기기를 확보하고 인증·네트워크·오프라인 실패 시험.

## 빌드와 CI
- macOS runner와 Windows runner 분리. lockfile, pinned toolchain, lint/typecheck/unit/integration/cargo tests, release build. 실제 OS 권한/디스플레이/창 제어는 물리 또는 검증 가능한 GUI 환경에서 수동 + automated harness.
- Linux 개발 환경에서는 cross-platform domain tests, UI dev preview 가능, Windows/macOS 기능 완료 표시 금지.
- Mac .app/.dmg, Windows installer (.msi/.exe), 서명/notarization은 유효한 사용자/조직 인증서로만. 미서명 개발 빌드는 명시. 자동 관리자/보안 우회 요구 금지.
- macOS privacy usage descriptions, login item opt-in, Windows WebView2 필요 여부, installer dependencies 명시. 제거 시 hooks stop/불필요 파일 cleanup, 데이터 보존/삭제 선택.
- releases/ 버전별 binaries + checksum, OS targets/support table, permissions, known issues, data export/restore. unsigned artifact는 test build.

## 증거 저장
EVIDENCE/<stage>/<os>/<id>/ : machine spec, build/commit, steps, screenshot/short mp4 (사용자 개인정보 없는 테스트 데이터), test outputs, perf metrics, fails. QA CSV 업데이트. 사용자에게 단계 보고와 최종 실제 앱 시연 영상(60~90초, 시연용 무음/권리 허용 자산만) 제공. ZIP 내 example는 모션 가이드이지 동작하는 앱 테스트가 아니다.

## 공식 기술 문서 (2026-12-24 확인한 설계 근거)
- Tauri architecture: https://v2.tauri.app/concept/architecture/
- Tauri OS webview versions: https://v2.tauri.app/reference/webview-versions/
- Tauri WebviewWindow: https://v2.tauri.app/reference/javascript/api/namespacewebviewwindow/
- Tauri plugin catalog: https://v2.tauri.app/plugin/
- Apple Quartz CGEvent: https://developer.apple.com/documentation/coregraphics/cgevent
- AppKit window collection behavior: https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct
- Apple canJoinAllSpaces: https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct/canjoinallspaces
- Microsoft IVirtualDesktopManager: https://learn.microsoft.com/en-us/windows/desktop/api/shobjidl_core/nn-shobjidl_core-ivirtualdesktopmanager
- Microsoft Core Audio EndpointVolume: https://learn.microsoft.com/en-us/windows/win32/coreaudio/endpointvolume-api
공식 문서는 Tauri의 시스템 webview·window capability와 CGEvent 처리, AppKit 창 동작 옵션, Windows 가상 데스크톱 공개 인터페이스의 제한, Windows 음량 API의 존재를 확인하는 근거다. 위 API는 전체 제품 구현 성공 보증이 아니다.
개발 시 SDK 및 최신 release docs에서 AX/CG tap 권한, Finder/Explorer context gate, SetWindowPos/dpi/UIA, 밝기, music provider auth scopes, 모바일 페어링 및 Claude hook의 실제 정책·호환성 검증. private API 사용 금지. 불확실한 것은 ADR + spike + 실기기 tests로 해결.

## Go/No-Go
- Stage 00~16(실제 stages 목록 기준) 모든 required ID 전수 추적되고 TODO/IN_PROGRESS가 없을 때 후보. 미지원이 있으면 표에 명확히 표시하고 사용자 판단을 요청. SDK로 불가능한 기능은 안전 폴백 사용하되 original 기능을 완전히 구현했다고 말하지 않는다.
- no severe data loss/security/focus traps; native Windows/macOS 동작; keyboard/accessibility/reduced motion; 실제 성능 측정; installer/reinstall/uninstall.
