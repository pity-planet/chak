# 공통 아키텍처 및 경량화 계약

## 스택 결정 (제안, Stage 00에서 실제 검증)
Tauri 2 + Rust core + TypeScript/Svelte 또는 작은 Vanilla TS UI (Stage 00에서 선택 고정). OS 내장 webview(WKWebView/WebView2) 사용, 브라우저 엔진 번들 금지. 실제 투명·nonactivating window가 Tauri로 어려우면 native panel wrapper/IPC를 쓰고 기능을 빼지 않는다. Native interop은 macOS Swift/Objective-C 또는 objc2 계열 Rust bindings, Windows windows-rs/Win32/COM. Mac과 Win의 구체 API를 공유 코드에 노출하지 않는다.
SQLite(WAL, migrations, FTS5 검증), OS Keychain / Credential Manager, scoped FS watcher, structured local events, async worker pool bounded. 모바일 companion은 thin native/cross-platform 또는 HTTPS local UI(페어링·신뢰성/인증·권한이 확보되는 방식). 휴대폰에 데스크톱 전체 앱을 이식하지 않는다.

## 추천 저장소
```text
apps/desktop-ui/          # shell & components, minimal dependency
apps/desktop-host/        # Tauri host, window/tray/hotkeys, IPC
apps/controller/          # thin Mobile companion UI
crates/core/              # commands, errors, capability, event contracts
crates/platform-macos/    # AppKit/AX/CG/CoreAudio, native shim only
crates/platform-windows/  # Win32/UIA/CoreAudio, windows-only dependencies
crates/storage/           # migrations, FTS, encryption/key vault interface
crates/jobs/              # scheduler, bounded queue
crates/modules/{window,media,file,focus,context,flow,recall,atlas,operator,bureau,agent,remote}/
crates/worker-protocol/   # subprocess restricted operations, versioned IPC
plugins/                  # manifest and samples
tests/{unit,integration,fixtures,platform,e2e}/
scripts/                  # bootstrap, checks, perf, package
EVIDENCE/                 # feature IDs / OS / release / recordings, no private data
```
의미는 유지하되 현실적 layout은 ADR 기록. dependency 방향: core <- adapter/module <- host; UI는 typed command/event only.

## 서비스 경계
```text
hotkey / drag / pointer / widget / remote -> CommandRouter
 -> validate typed args + permissions + capabilities + approval
 -> pure domain services / platform adapter / jobs
 -> typed Result & EventBus -> UI (state store, actual ACK)
 -> activity ledger (redacted), SQLite
```
UI에서 OS/DB 직접 access 금지. 웹뷰에 arbitrary JS/HTTP shell bridge 금지. 외부 페이지는 기본 브라우저. frontend navigation allowlist. Native adapter의 FFI unsafe 부분은 작은 wrapper+테스트. 플랫폼 간 공유 data model, command routing, UI, tests는 common; native FFI only target-specific compile.

## Platform Adapter 표
| 계약 | macOS 후보 | Windows 후보 | fallback |
|---|---|---|---|
| surfaces | AppKit NSPanel/NSWindow, native Tauri window | HWND/tool window, SetWindowPos, work area | app-owned regular window |
| window inspect/move | AXUIElement 권한/API, NSWorkspace/CG window info 최소 | UIA/EnumWindows/SetWindowPos/DPI APIs | 자체 창만, 수동 안내 |
| hotkey / gate | global shortcut, CGEvent tap + AX focused role | RegisterHotKey, approved LL hook + UIA | 앱 내 단축키, hook off |
| virtual desktops | 공개 지원 제스처/사용자 지정 native shortcut 검증 | IVirtualDesktopManager 제한, native shortcut 검증 | 작업 전환 안내 |
| brightness | 검증 가능한 OS/hardware public mechanism | WMI built-in panel / DDC/CI external supported | OS settings, unsupported |
| volume | CoreAudio output property verified | WASAPI/IAudioEndpointVolume | OS 제어 화면 열기 안내 |
| app list/launch | NSWorkspace/bundle IDs, selected app paths | Start apps/registered IDs/approved executable paths | user add explicit app |
| media | public/player/provider authorized metadata | Windows authorized media session/provider | player launch, metadata unavailable |
| file/system | security-scoped paths when required, Finder safe action | IFileOperation/recycle semantics or Explorer safe action, Win paths | copy/preview; never permanent delete |
| watch | FSEvents compatible watcher | ReadDirectoryChangesW compatible watcher | user refresh |
| clipboard | explicit opt-in NSPasteboard change count bounded | Clipboard listener | manual paste |
| credential | Keychain | Credential Manager / DPAPI-backed vault | no plaintext |
| power | sleep/wake, screen lock notifications | Windows power/session notifications | pause on known offline |
각 후보 API는 Stage 00/각 stage에서 actual target OS 버전 SDK로 compile/test. private API/registry hacking/Explorer injection/unsigned kernel drivers 금지.

## 저장 모델
- schema version + migration transaction + backup + repair.
- projects(project_id,name,color,archived,rev), resource_refs(ref_id,kind,uri,project,local_device_id), path_aliases(project,device,alias,root), snapshots(project,device,app_ids,normalized_window_rects,links,created_at).
- layouts(surface_id,monitor_id,edge,pin,width,position,revision), widgets(widget_id,type,props,layout,enabled), actions/user_shortcuts, provider_config(no secrets).
- jobs(id,kind,inputs handle,output_scope,status,progress,created,updated,error_code,checksum), run_ledger(minimal IDs, timestamps, outcome), workflows(schema,version,nodes).
- history(source,type,local pointer,text optional,expires_at,excluded), FTS index with delete propagation; asset_refs/cache.
- focus_sessions, habits, checks, notes, dday, approved apps & friction policy.
- paired_devices(actor_id,fingerprint,scope,revoked_at,last_seen), credential references only.
파일/DB 암호화 여부와 OS 권한을 명시. sensitive content는 기본 수집 안 함; 강한 암호화가 필요한 store는 vault key와 검증된 암호화 엔진 선택. user backup/export와 삭제.

## 성능 예산 (초기 목표, 실측으로 조정)
테스트 장치 기록: 보통 Mac Apple Silicon/8~16GB, Windows x64(8~16GB) 및 가능 시 ARM64; OS 버전/디스플레이/power mode.
| 지표 | 목표 | 방법 |
|---|---|---|
| clean 설치 크기 | 기본 앱 <=60MB (OS webview 별도, optional engines 미포함) | 실제 installer bytes |
| idle memory | 전체 process tree RSS/working set <=100MB 목표, 경고 150MB; OS 공유 메모리 구분 | 5분 warm/10분 idle median/peak |
| idle CPU | 평균 <=0.5% of machine capacity, timer/agent/media off | 60s 샘플, 5분 idle, foreground baseline |
| hotkey render | warm p95 <=180ms, first interaction <=250ms | 30회 monotonic trace, UI paint marks |
| cold ready | <=2s target | 10회, signed build |
| 모션 | visible 60fps target, p95 frame <=20ms, 숨김 RAF 0 | 30 반복/trace |
| 검색 | 5만 metadata rows p95 <=200ms, disk contents on demand | fixed synthetic corpus |
| heavy jobs | UI input p95 <=150ms during 3 file jobs | actual process cpu/mem |
| hidden work | 모듈 off 상태 OS watch/remote/AI/render disabled | instrumentation/idle process handles |
초과 시 측정 파일 기록 → lazy window reuse vs destroy, native rendering of tiny edge strip, source event debounce, bounded thumbnails, lower decode/animation, worker concurrency 조절. 초기 성능 수치는 보장 값 아님; 검증되지 않은 "가벼움" 홍보 금지.
- 아무 앱도 상시 화면 캡처/AI polling/idle JS animation loop 하지 않음.
- 1 foreground shell webview 우선, detached/PiP opt-in, hide 후 필요하면 memory pressure unload. 위젯 여러 개마다 별도 webview 금지.
- heavy engines optional downloads only opt-in; checksum/version/license, 별도 worker 및 terminate/cancel.
- index batch (bounded queue, capacity, backpressure); file watch event driven; remote only enabled when paired/host toggle; idle reconnection exponential.
