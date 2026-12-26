# 명령, IPC 및 플랫폼 어댑터 계약
아래는 구현 설계 예시. 언어 바인딩은 자동 생성/typed schema 검증. API 이름은 내부 계약으로 변경 시 migration + ADR.

```ts
type Capability = "available"|"needs_permission"|"unsupported"|"disconnected"|"busy";
type Result<T> =
 | {ok:true; value:T; requestId:string; warnings?:string[]}
 | {ok:false; code:"PermissionDenied"|"Unsupported"|"InvalidInput"|"Conflict"|
     "NotFound"|"Timeout"|"Cancelled"|"PartialFailure"|"SecurityDenied"|"Internal";
     message:string; requestId:string; partial?:unknown};
type Request = {schemaVersion:1; requestId:string; command:string; args:unknown;
  source:"local-ui"|"hotkey"|"workflow"|"remote"; actorId?:string};
type Event = {type:string; revision:number; emittedAt:string; requestId?:string; payload:unknown};
type Display = {id:string; workArea:{x:number;y:number;w:number;h:number}; scale:number};
type WindowRef = {deviceId:string; opaqueId:string; appId:string; title?:string;
  bounds:{x:number;y:number;w:number;h:number}; monitorId:string; movable:boolean};
type JobStatus = "queued"|"running"|"cancelling"|"succeeded"|"failed"|"partial";
```
모든 입력은 schema(알 수 없는 fields reject), size/limits, actor scope 및 capability 검증. 요청 ID 중복 방지, mutation idempotency; command allowlist. 객체 식별자로 파일 참조: UI가 선택한 파일 핸들/승인 경로. remote에게 raw absolute paths 과도 노출 금지.
UI는 typed events를 구독, revision mismatch면 minimal snapshot 요청. 멱등 resume, timeout/error. F09 작업 완료는 결과 output.exists + format validation 후만. CommandHandler와 PlatformAdapter test doubles는 test only.

## 명령 목록 (핵심)
| command | args / 결과 | 권한·특이사항 |
|---|---|---|
| capabilities.snapshot | {} → registry | status와 이유/설정 링크 |
| surface.toggle/set_mode | surfaceId, monitorId, mode | passive/focus/pinned/detached |
| window.list | monitor/filter | 권한/제목 최소 |
| window.register_edge_slot/recall_slot/fold_slot/release_slot | opaque window ID/slotId | W12, original geometry+recovery, no embed |
| window.activate/snap/restore | opaque window ID, preset | 실제 geometry/readback, stale window reject |
| keymap.configure/test | platform, enabled | local-only; 권한 / fixture |
| control.get/set | brightness/volume/mute, display/output, value | range, actual ack, throttle |
| desktop.step | direction | supported/shortcut fallback; 실제 OS 검증 |
| apps.list/launch | query/appId | installed app ID; no command string |
| files.plan | approved input handles, action/options | preview output/dry-run |
| files.enqueue/cancel/retry | planId/jobId | no overwrite, approval as needed |
| media.status/control | provider, action | user authorized provider |
| widgets.update | widgetId, settings, layout | local model revision |
| timer.control | timerId, action, duration | monotonic clock |
| focus.challenge | appId | scope friction only |
| notes/habits/checklist/days CRUD | typed payload | local inputs |
| context.save/restore | project/snapshotId | preview, partial report |
| history.search/delete | query, scoped ids | opt-in/retention |
| atlas.link/tag | approved refs, projectId | local |
| flow.rule/preview/run | ruleId, planId | no silent file moves |
| workflow.preview/run/cancel | workflowId, planId | dry run, scope, run ledger |
| bureau.extract/compare/redact/export | approved refs/profile/planId | actual outputs, user review |
| agent.status | agentId | official event only; stale state |
| remote.pair/revoke | device identity/scopes/challenge | local consent; no insecure HTTP |
Remote allowed subset explicit: controls, desktop.step, allowlisted apps.launch/context.restore, timer/media/status/widget commands (scopes); never file delete/path enumeration/workflow arbitrary script. Agent task strings may contain sensitive info so summary opt-in only.

## Native platform trait sketch
```rust
pub trait PlatformAdapter {
    fn capabilities(&self) -> Capabilities;
    fn list_displays(&self) -> Result<Vec<Display>, AppError>;
    fn foreground(&self) -> Result<Option<WindowRef>, AppError>;
    fn list_windows(&self, filter: WindowFilter) -> Result<Vec<WindowRef>, AppError>;
    fn place_window(&self, id: WindowId, rect: Rect) -> Result<Rect, AppError>;
    fn invoke_surface(&self, request: SurfaceRequest) -> Result<SurfaceState, AppError>;
    fn set_control(&self, target: ControlTarget, value: ControlValue) -> Result<ControlValue, AppError>;
    fn get_control(&self, target: ControlTarget) -> Result<ControlValue, AppError>;
    fn launch(&self, app: ApprovedAppId) -> Result<LaunchReceipt, AppError>;
    fn safe_selection_context(&self) -> Result<SelectionContext, AppError>;
}
```
Window interaction, permissions, native event handling must preserve main-thread constraints and avoid blocking low-level hook callbacks. Mac-specific FFI Windows binary에 링크 금지, vice versa. Safe default는 Unsupported/PermissionDenied.
