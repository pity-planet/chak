import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type CapabilityState = "available" | "needs_permission" | "unsupported" | "disconnected" | "busy";
export interface Capability {
  id: string;
  label: string;
  state: CapabilityState;
  reason: string | null;
  canOpenSettings: boolean;
}
/** Windows only. The bulge at an edge; `share` is how much of the push is done, null when it goes. */
export interface NubState { turn: number; side: "left" | "right" | "top"; share: number | null; reduce: boolean }
/** Windows only. The form a Slide Over card hangs in; `card` is where the window lies in it, all in points. */
/** Figures of the usage shape at the edge of the screen, worked out by the host. */
export interface MeterPlan { name: string; probe?: boolean; bars: { name: string; share: number; value: string; reset: string }[]; note: string; color: [number, number, number] }
export interface MeterRing { name: string; share: number; label: string; second: [number, string] | null; says: { figures: [string, string][] } | { plan: MeterPlan }; color: [number, number, number]; app: string | null }
export interface MeterView {
  turn: number;
  place: { side: "left" | "right"; dot: number; scale?: number; reduce: boolean } | null;
  rings: MeterRing[];
  sheet: { plans: MeterPlan[]; period: number; show: number; rows: [string, string, string][]; total: [string, string]; budget: string; note: string } | null;
}
export type MeterTell = { what: "opened" } | { what: "period" | "show" | "budget"; value: number } | { what: "moved"; value: "left" | "right" };
/** A level, or a picture with perhaps a number, at a side of the screen. */
export interface HudSign { turn: number; side: "left" | "right"; reduce: boolean; icon: string; number: number | null }
/** A line of a menu; one without an id is a rule. */
export interface MenuLine { id: string; text: string; checked?: boolean; off: boolean; sub: MenuLine[] }
export interface MenuFlow { turn: number; way: "lay" | "open" | "gone"; lines: MenuLine[]; main?: [number, number]; sub?: [number, number] | null; reduce: boolean }
export interface RimFlow { turn: number; way: "come" | "stay" | "shut" | "go" | "none" | "open"; edge: "left" | "right"; w: number; h: number; card: [number, number, number, number]; many: boolean; wide: boolean; phone: boolean; radius: number; reduce: boolean }
/** Windows only. `moves`: whether this version lets it go to another side. */
export interface Taskbar { edge: "left" | "top" | "right" | "bottom"; hides: boolean; moves: boolean; thin: boolean }
/** Windows only. How the panel comes or goes: look/liquid.ts. */
export interface Flow {
  /** Raised with every change of mind, so that an older one ends. */
  turn: number;
  way: "come" | "go" | "none";
  kind: "card" | "circle" | "quarter" | "bulge" | "sheet" | "hang" | "rise" | "dock";
  /** The tile of the Dock it rises out of: from and to, in points of the window. */
  from?: [number, number] | null;
  edge: "left" | "right" | null;
  w: number;
  h: number;
  page: string;
  /** Nothing of it could be seen before. */
  fresh: boolean;
  /** Something else brings it here, so it is whole at once. */
  whole: boolean;
  reduce: boolean;
}
/** Windows only. A drop on its way between the side of the screen and a window, in points of the clear window it is drawn in. */
export interface AirDrop {
  turn: number;
  way: "come" | "go";
  side: "left" | "right" | "top" | "bottom";
  /** Where along the side it hangs, and where that side is. */
  at: number;
  line: number;
  frame: [x: number, y: number, w: number, h: number];
  radius: number;
  glow: { hue: string; x: number; y: number; rx: number; ry: number; rest: number } | null;
}
/** Windows only. What is said at the upper edge; without a title, that it is over. */
export interface Said { turn: number; icon: string; title: string; text: string; buttons: string[]; hue: string; hold: number | null; opens: boolean; small?: boolean }
export interface Status {
  tourStart?: string | null;
  version: string;
  os: string;
  demo: boolean;
  perf: boolean;
  paused: boolean;
  storage: { state: "ready" } | { state: "migrated"; from: number } | { state: "recovered" };
  schemaVersion: number;
  revision: number;
}
export interface Module {
  id: string;
  label: string;
  stage: number;
  built: boolean;
  enabled: boolean;
}
/** Keys of a Windows keyboard with another meaning: the Copilot key as Alt, Caps Lock between Hangul and Latin. */
/** `lock`: whether the upper row sends plain keys; null where that cannot be asked. */
export type KeyPair = [number, number];
export type KeyChange = "capture" | "cancel" | "off" | { add: KeyPair } | { remove: number } | { keep: number };
export interface SpecialKeys { pairs: KeyPair[]; alt: boolean; hangul: boolean; row: { on: boolean; keys: string[] }; lock: boolean | null }
export interface Hotkey {
  action: string;
  label: string;
  accelerator: string | null;
  defaultAccelerator: string;
  active: boolean;
  reason: string | null;
}
export interface Settings {
  autoUpdate?: "1" | "0";
  theme: "dark" | "light" | "system";
  motion: "system" | "reduced";
  contrast: "system" | "high";
  palette: "neutral" | "lcd" | "amber" | "blue" | "pixel";
  textSize: "normal" | "large" | "larger";
}
/** Shown before the saved settings have arrived. */
export const DEFAULT_SETTINGS: Settings = { theme: "dark", motion: "system", contrast: "system", palette: "neutral", textSize: "normal" };
export interface PagerPage { id: number; source: string; text: string; at: string }
export interface WeatherView {
  weather: { forecast?: { day: string; sky: string; low: number; high: number }[]; hourly?: [string, number][]; place: string; temperature: number; feelsLike: number | null; humidity: number | null; high: number | null; low: number | null; rain: number | null; sky: string; sunrise: string | null; sunset: string | null; wind: number | null; windFrom: number | null; hours: number[]; atUnix: number };
  /** The service could not be reached; this is the last answer. */
  old: boolean;
}
/** `targets` holds an app identifier, path or address per operating system; links have one under "any". */
export interface ProjectRef { snapshotApp?: string; kind: "app" | "file" | "folder" | "link"; label: string; targets: Record<string, string> }
export interface Project { includeTabs?: boolean; id: string; name: string; color: string; note: string; archived: boolean; tags?: string[]; preferred?: boolean; autoSave?: boolean; refs: ProjectRef[]; snapshotAt: string | null; windowCount: number }
export interface PlanStep { index: number; kind: ProjectRef["kind"]; label: string; state: "ready" | "open" | "missing" | "needs_mapping" }
export interface RestoreReport { refs: { label: string; kind: ProjectRef["kind"]; outcome: "opened" | "already_open" | "skipped" | "missing" | "needs_mapping" | "failed" }[]; windows: ItemReport[] }
export interface Following { on: boolean; current: string | null; byItself: string | null; history: { at: string; id: string; name: string; opened: number; missing: number; failed: number; windows: number }[] }
export type Merge = "new" | "same" | "update" | "older" | "conflict";
export interface Suggestion { id: string; days: number; apps: [string, string][] }
export interface RecallItem { score:number; reason:string|null; project:string|null; id: number; kind: "text" | "link" | "file"; text: string; source: string | null; at: number; length: number; missing: boolean }
export interface RecallState {
  prefs: { fileRefs:boolean;clipboard: boolean; days: number; megabytes: number; excluded: [string, string][] };
  count: number;
  bytes: number;
  /** Copies that looked like secrets, since the app started. */
  leftOut: number;
  listening: boolean;
}
export interface SharePeer { id: string; name: string; system: "macOS" | "Windows"; clipboard: boolean; ask: boolean; hands: boolean; side?: number; pressure?: number; linked: boolean }
export interface Transfer { id: number; way: "in" | "out"; peer: string; peerName: string; name: string; count: number; bytes: number; done: number; state: "waiting" | "moving" | "done" | "failed" | "stopped"; message: string | null; clip: boolean }
export interface BoardScreen { x:number; y:number; w:number; h:number }
export function canDrive(state: ShareState, peer: SharePeer): boolean {
  if (!peer.linked) return false;
  const group = state.board?.[peer.id];
  return group?.known ? group.desk.pointer && group.desk.keyboard : peer.system === "Windows";
}

export interface ShareState {
 driving?:string|null;
 board?: Record<string,{desk:{screens:BoardScreen[]; pointer:boolean; keyboard:boolean; clipboard:boolean; files:boolean}; x:number;y:number;known:boolean}>;
  running: boolean; name: string; peers: SharePeer[]; inbox: string;
  now: { visible: number; found: { place: string; name: string }[]; pairing: { name: string; system: string; code: string; answered: boolean } | null; trouble: string | null; linked: string[]; transfers: Transfer[]; blocked: boolean } | null;
}
export interface FindStatus { on: boolean; scope: "mine" | "all"; more: string[]; reading: boolean; failed: string | null }
export interface FoundFile { name: string; place: string; folder: boolean; size: number | null; changed: number | null }
export interface Found { on: boolean; reading: boolean; failed?: string | null; turn?: number; total: number; hits: FoundFile[] }
export interface Disk { total: number; free: number; whole: boolean; reading: boolean; ready: boolean }
export interface Part { id: number; name: string; size: number; files: number; kind: "folder" | "file" | "small" | "package" | "closed"; denied: boolean; parts: Part[] }
export interface SpaceView { part: Part; trail: [number, string][]; movable: number[]; unseen: number; all: number; disk: boolean; home: boolean }
/** Files with the same content; the first is the one most worth keeping. */
export interface Twins { size: number; files: { id: number; name: string; folder: string }[] }
export interface Spare { id: number; why: "remade" | "installer" | "download" | "large"; name: string; folder: string; size: number; days: number }
export interface AtlasItem { path:string|null;original:string|null;
  id: string; title: string; kind: "image" | "video" | "audio" | "pdf" | "text" | "link" | "other";folder:boolean;
  tags: string[]; collections: string[]; rating: number; note: string; projectIds: string[]; addedAt: string;
  facts: { width: number | null; height: number | null; pages: number | null; seconds: number | null; codec: string | null; characters: number | null; bytes: number };
  state: "ok" | "changed" | "missing"; link: string | null;
}
export interface AtlasView { total: number; found: number; items: AtlasItem[]; tags: string[]; collections: string[] }
export type FlowCondition = {mime:string}|{ocr_contains:string}| { extension: string[] } | { name_contains: string } | { kind: string } | { larger_than: number } | { smaller_than: number } | { older_than_days: number } | "wrong_extension";
export type FlowAction = "archive"|{tag:{label:string}}| { rename: { template: string } } | { move_to: { folder: string } } | { copy_to: { folder: string } } | { convert_to: { format: "jpeg" | "png" | "webp" } };
export interface FlowRule {
  rule: { id: string; name: string; folder: string; on: boolean; conditions: FlowCondition[]; action: FlowAction };
  folderName: string; targetName: string | null; watching: boolean; folderExists: boolean;watchError:string|null;
}
export interface FlowStep { state: string; destination: string; from: string; name: string; to: string; folder: string; problem: string | null }
export interface FlowResult { batch: number; done: number; failed: [string, string][]; skipped: number }
export interface FlowBatch {failure:string|null; batch: number; rule: string; at: string; done: number; undone: number }
export type Trigger = | {kind:"hotkey";keys:string}
  | { kind: "manual" } | { kind: "timer_done" } | { kind: "agent_waiting" }
  | { kind: "daily"; hour: number; minute: number; weekdays: boolean[] }
  | { kind: "folder"; folder: string } | { kind: "app"; id: string };
export type Work =
  | { kind: "do"; action: string; args: Record<string, string | number> }
  | { kind: "if_time"; from: number; to: number } | { kind: "if_weekday"; weekdays: boolean[] } | { kind: "if_app"; id: string; running: boolean }
  | { kind: "wait"; seconds: number } | { kind: "script"; id: string }
  | { kind: "ai"; instruction: string; file: string; outside: boolean };
export interface WorkflowNode { id: string; work: Work; after: string[] }
export interface WorkflowRow {
  workflow: { schema: number; id: string; name: string; on: boolean; trigger: Trigger; nodes: WorkflowNode[] };
  reach: string[]; running: boolean;
  /** Started by hand around this minute of the day on several days. */
  usualMinute: number | null;
}
export interface WorkflowRun { run: number; workflow: string; name: string; at: string; by: string; failed: number; undo: number; steps: { id: string; outcome: "done" | "failed" | "skipped" | "not_now" | "cancelled"; said: string; ms: number }[] }
export interface OperatorState { patterns: [string, string, number][];
  workflows: WorkflowRow[]; runs: WorkflowRun[]; schema: number;
  scripts: { id: string; name: string; args: string[]; folder: string | null; network: boolean; seconds: number; valid: boolean }[];
  actions: { id: string; label: string; reach: string; inputs: [string, string, string][] }[];
}
export type PiiKind = "resident" | "foreign" | "phone" | "email" | "card" | "account" | "passport" | "license" | "address" | "business" | "word";
export interface TableSchema { columns: { name: string; aliases: string[]; required: boolean; kind: "text" | "number" | "date" }[]; keys: string[] }
export type PaperOut = "xlsx" | "csv" | "docx" | "markdown";
export type BureauInput = { encoding: "auto"|"utf8"|"korean"; locale: "ko"|"us"|"de" };
export type BureauReview = { ticket:number; states:{id:number; name:string; error:string|null}[]; sheets:[string,string[][]][] };
export type BureauWork =
  | {kind:"raster";digest:string;areas:number[][]}
  | { kind: "take"; out: PaperOut; letters: boolean } | { kind: "mask"; choices?:[string,boolean][]; kinds: PiiKind[]; words: string[]; letters: boolean }
  | { kind: "merge"; ticket?:number; schema: TableSchema; letters: boolean } | { kind: "report"; ticket?:number; schema: TableSchema; title: string; out: PaperOut; letters: boolean }
  | { kind: "compare"; normalize?:{spaces:boolean;breaks:boolean;characters:boolean}; letters: boolean } | { kind: "evidence"; needs?:string[] };
export interface BureauState {
  papers: { id: number; name: string; format: "txt" | "csv" | "docx" | "xlsx" | "hwpx" | "hwp" | "pdf" | "image" | "protected" | "unknown"; can: { extract: boolean; tables: boolean; redact: boolean; why: string | null } }[];
  jobs: (Job & { file: string | null; said: string | null })[];
}
export interface PaperView {
  name: string; total: number; warnings: string[]; lines: { text: string; at: string }[];
  counts: { kind: PiiKind; label: string; count: number }[]; hits: { kind: PiiKind; text: string; at: string }[];
}
export interface AiStatus {
  prefs: { provider: "none" | "local" | "claude"; model: string; localPort: number; localModel: string; perDay: number };
  hasKey: boolean; usedToday: number; canReachClaude: boolean; models: { id: string; name: string; in: number; out: number }[];
}
export interface AiReady { ticket: number; text: string; instruction: string; masked: Record<string, number>; characters: number; to: string; outside: boolean; mostDollars: number | null }
interface Kept { id: string; updatedAt: string }
export interface NoteItem extends Kept { text: string; project?: string; pinned?: boolean; createdAt?: string; deletedAt?: string }
/** `due` is the day it has to be done by. */
export interface CheckItem extends Kept { title: string; done: boolean; project?: string; due?: string }
/** `week` runs from Monday; null marks a day the habit rests. */
export interface HabitItem extends Kept { title: string; weekdays: boolean[]; done: string[]; streak: number; week: (boolean | null)[]; doneToday: boolean }
export interface DayItem extends Kept { title: string; date: string; repeat: "none" | "yearly" | "monthly" | "weekly"; next?: string; left?: number; zone?: string }
export interface EventItem extends Kept { title: string; day: string; start: string | null; end: string | null }
export interface ItemOf { note: NoteItem; check: CheckItem; habit: HabitItem; day: DayItem; event: EventItem; alarm: AlarmItem }
export type ItemKind = keyof ItemOf;
export type CardSize = "1x1" | "2x1" | "2x2";
export interface UsageReport { days: { day: string; total: number; longestBreak: number; hours: number[] }[]; apps: { id: string; name: string; seconds: number }[] }
/** `own` was written down here and can be taken away here. */
export interface DayEvent { uid: string; title: string; location: string | null; startUnix: number | null; endUnix: number | null; allDay: boolean; day: string; own: boolean }
/** How things stand with a list of the Mac; null where there is none. */
export interface AppleDevice { id: string; name: string; model: string; phone: boolean; near: boolean }
/** The iPhone spoken to directly, without anything pressed there. Windows only. */
export interface PhoneSetup {
  winget: boolean;
  apple: "missing" | "closed" | "running" | "starting" | "broken" | "unknown";
  video: "ready" | "missing" | "failed" | "unknown";
  receiver: boolean;
  cached: boolean;
}
export interface NearState { phones?: [string, string][]; issue?: string | null; paired: boolean; waits: boolean; pin: string | null }
/** The network this computer makes for phones and tablets. Windows only. */
export interface DirectState { on: boolean; guests: number; name: string; svg: string }
/** Windows only. `air`: the Wi-Fi card lent to it, which takes the network away meanwhile; `left`: seconds until that ends by itself. */
export interface AirDrop { on: boolean; always: boolean; old: boolean; ready: boolean; can: boolean; net: boolean; air: "off" | "starting" | "standby" | "on" | "ending"; reason?: string; left: number | null; around: { name: string; at: string }[] }
/** A screen of this computer on a tablet. Windows only. */
export interface PadState { on: boolean; seen: boolean; address: string; svg: string }
export interface Iphone {
  missingPair?:boolean;
  on: boolean; screen: boolean; receiver: boolean; seen: boolean; hands: boolean; reach: boolean; words: boolean; name: string; battery: number | null; status: "off" | "missing" | "away" | "refused" | "on"; quiet: Record<string, string>;
  notices: { uid: number; app: string; name: string; title: string; text: string; date: string; rings: boolean; yes: string | null; no: string | null }[];
}
export type Link2Mac = "off" | "asking" | "on" | "refused" | null;
export interface Reminder { id: string; title: string; day: string | null; time: string | null }
export interface TodayState {
  layout: { id: string; size?: CardSize; wide?: boolean }[] | null;
  battery: { percent: number; charging: boolean; plugged: boolean; minutesLeft: number | null } | null;
  schedule: { calendars: string[]; links: { id: string; name: string }[]; events: DayEvent[]; unreadable: string[] };
  agenda: { calendar: Link2Mac; reminders: Link2Mac };
  usage: { apps: { id: string; name: string; seconds: number }[]; total: number; longestBreak: number; hours: number[] } | null;
  usageOn: boolean;
  /** Days a finished day is kept. */
  usageKeep: number;
  excluded: string[];
  guard: { on: boolean; apps: [string, string][]; minutes: number };
  held: { appId: string; name: string; code: string } | null;
}
export type RemoteScope = "status" | "control" | "launch" | "media" | "timer";
export interface RemoteState {
  /** What the user chose; `listening` is what is really going on. */
  on: boolean;
  listening: boolean;
  devices: { id: string; name: string; scopes: RemoteScope[]; pairedAt: string; connected: boolean }[];
  asking: { name: string; code: string } | null;
}
export interface AlarmItem { id: string; time: string; label: string; weekdays: boolean[]; on: boolean; updatedAt: string; /** Rings once, on this day only. */ date?: string }
export interface Cycle {
  settings: {work: number; short: number; long: number; repeat: boolean};
  resting: boolean; completed: number; until: number | null; paused: boolean; seconds: number; total: number;
}
export interface AlarmState { ringing: { token: number; id: string; label: string; time: string; since: number } | null; next: { id: string; at: number; label: string } | null }
export type TimerPlan =
  | { kind: "break"; seconds: number }
  | { kind: "countdown"; seconds: number }
  | { kind: "stopwatch" };
/** How much of their plans the coding assistants used, and their tokens by model. */
export interface Spend {
  prefs: { on: boolean; alerts: boolean; edge: "left" | "right"; /** Share of the usable height, 0 at the top. */ height: number; period: number; show: number; budget: number };
  /** The five hours and the week; null is not known. */
  plans: { id: string; name: string; windows: ({ name: string; used: number; reset: string } | null)[]; age: string | null; hint: string | null; /** What is missing for figures, or for new ones: a connection, the first use of it, or room beside a status line of the user's own. */ state: "connect" | "wait" | "theirs" | "use" | null }[];
  lines: { model: string; name: string; tokens: number; cost: number | null; claude: boolean; share: number }[];
  budgets: number[];
}
export interface TimerView {
  plan: TimerPlan | null;
  phase: "idle" | "running" | "paused" | "complete";
  elapsed: number;
  remaining: number | null;
  resting: boolean;
  round?: number;
  revision: number;
}
export interface AgentSession {
  id: string;
  agent: string;
  status: "started" | "working" | "waiting_for_approval" | "waiting_for_input" | "completed" | "failed" | "ended" | "unknown";
  /** The last thing heard is too old to rely on. */
  stale: boolean;
  secondsSinceNews: number;
  appId: string | null;
  /** Only when the user asked to see them. */
  folder: string | null;
  tool: string | null;
}
export interface AgentState {
  connected: boolean;
  notify: boolean;
  sessions: AgentSession[];
  detail: boolean;
}
/** The menu bar: its ground, one colour for what stands in it, and the folder. */
export interface MenubarPrefs {
  ground: boolean;
  kind: "color" | "gradient" | "blur";
  /** 0 to 1: how much of the wallpaper comes through. */
  clear: number;
  color: string;
  end: string;
  tint: boolean;
  ink: string;
  folder: boolean;
  opens: "sheet" | "bar";
  seconds: number;
}
export interface MenubarState { prefs: MenubarPrefs; supported: boolean; access: boolean; plain: { color: string; bright: boolean } }

/** The Dock without a background. */
export interface Load {
  /** Share of all cores, 0 to 1. */
  cpu: number;
  memoryUsed: number;
  memoryTotal: number;
  down: number;
  up: number;
  heat: number;
  apps: { id: string; name: string; cpu: number; memory: number }[];
}
export interface ShelfItem { kind: "app" | "place" | "trash" | "window" | "line"; name: string; appId: string | null; running: boolean; badge: string | null }
export interface BarPrefs {
  keep:boolean; conflict:boolean; top:"now"|"search"|"notices"|"off";
  on: boolean;
  kind: "plain" | "widgets";
  widgets: string[];
  clock: "led" | "round" | "plain";
  look: "marks" | "shades" | "original";
  color: string;
  autoHide: boolean;
  /** Comes over an app that fills the whole screen, too. */
  overFull: boolean;
  /** The user's own order of the apps and folders of the system Dock (shelf/order.ts). */
  order: string[];
}
/** Apps that slide in from the side, in the order they were put there. */
export interface OverState {
  /** `kept`: stays out when something else is chosen. Windows only. */
  items: { slot: number; appId: string; appName: string; shown: boolean; kept?: boolean }[];
  /** Windows only: a phone that is not among them can be brought. */
  phone?: boolean;
  /** The list of apps was opened to put one here. */
  adding?: boolean;
}
export interface LedgerRow {
  at: string;
  command: string;
  source: string;
  outcome: string;
  durationMs: number;
}

export interface Rect { x: number; y: number; w: number; h: number }
export interface WindowInfo {
  id: string;
  appId: string;
  appName: string;
  title: string | null;
  bounds: Rect;
  displayId: string | null;
  minimized: boolean;
  focused: boolean;
  movable: boolean;
  resizable: boolean;
  fullscreen: boolean;
}
export type Edge = "left" | "right";
export type Preset =
  | "left_half" | "right_half" | "top_half" | "bottom_half"
  | "top_left" | "top_right" | "bottom_left" | "bottom_right"
  | "left_third" | "center_third" | "right_third" | "left_two_thirds" | "right_two_thirds"
  | "center" | "maximize";
export interface PlaceReport { status: "exact" | "partial" | "refused"; requested: Rect; actual: Rect }
export interface Slot {
  id: number;
  windowId: string;
  appId: string;
  appName: string;
  edge: Edge;
  width: number;
  fold: "minimize" | "return";
  state: "folded" | "shown" | "stale";
}
export interface ItemReport {
  appName: string;
  outcome: "done" | "partial" | "refused" | "app_not_running" | "window_missing" | "failed";
}
export interface Layout { id: string; name: string; createdAt: string; windows: { app_name: string }[] }
export interface AppInfo { id: string; name: string; running: boolean }
export interface SlidePrefs {
  edge: Edge;
  width: number;
  mode: "docked" | "floating";
  pinned: boolean;
  edgeTrigger: boolean;
  overFullscreen: boolean;
  desktopKeys: boolean;
  cornerDial: boolean;
  edgeOpensSlider: boolean;
  readSelection: boolean;
  /** Which screen panels open on. */
  monitor: "pointer" | "window" | "primary";
  allDisplays: boolean;
  dialHolds: DialJob[];
  pushEffort?: number;
  edgeCalls: "touch" | "push" | "click";
  overWide: boolean;
  overLeaves: boolean;
  dragSnap: boolean;
  dialStep: number;
  dialReverse: boolean;
  dialLook: "light" | "plain";
  keyDisplay: boolean;
  darkest: number;
  floating: Rect | null;
}
/** What the slider holds and the side it is at, both told by the host: light at the left, sound and timer at the right. */
export interface Slider { edge: Edge; target: "volume" | "brightness" | "timer" }

export interface Audio { device: string; level: number | null; muted: boolean | null }
export interface Brightness { displayId: string; name: string; level: number | null; reason: string | null }
export type SelectionContext =
  | { kind: "nothing" }
  | { kind: "files"; count: number; kinds: string[] }
  | { kind: "text"; characters: number };
export interface Link { id: string; label: string; url: string; path?: string }

export type PlayerId = "apple_music" | "spotify" | "system";
export interface Track { state: "playing" | "paused" | "stopped"; title: string; artist: string; album: string; year: number | null; seconds: number | null; position: number | null }
export interface AmbientState {
  sourceApp?: AppInfo | null;
  prefs: {
    on: boolean;
    scene: "glass" | "color" | "cards" | "pixels";
    ground: "dark" | "light" | "color";
    swatch?: string | null;
    /** How the song is named: large on the screen, small in the card of the buttons, or not at all. */
    words: "large" | "card" | "none";
    framing: "wide" | "medium" | "close" | "larger" | "full";
    display: string | null;
    browserMusic: boolean;
    onlyPlaying: boolean;
    /** How finely the cover is cut into squares. */
    detail: "coarse" | "medium" | "fine";
    season: "none" | "spring" | "summer" | "autumn" | "winter" | "auto";
    connected: PlayerId[];
    hasPhoto: boolean;
    /** The light follows how loud the music is. */
    sound: boolean;
    remote?: boolean;
    history: boolean;
  };
  tint: string;
  player: PlayerId | null;
  track: Track | null;
  slots?: { id: number; place: number; cover: string | null }[] | null;
  covers?: (string | null)[] | null;
  cover: string | null;
  /** Seconds of music today; null without a record. */
  today: number | null;
  /** null: the player does not say. */
  liked: boolean | null;
  /** Takes favourites and songs for playlists. */
  spotify?: boolean;
  keeps: boolean;
  /** Presses on the desktop reach the scene. */
  pressable: boolean;
  /** Why the sound cannot be measured here. */
  soundMissing: string | null;
  soundSilent: boolean;
  photo: string | null;
  players: { id: PlayerId; name: string; installed: boolean; running: boolean }[];
}
export interface Playlist { id: string; name: string }
export interface HeardSong { id: number; at: string; player: PlayerId; title: string; artist: string; album: string; what: "heard" | "liked" | "unliked" }
/** All days with music, the latest first, and everything of one of them in its order. */
export interface SongArchive { favourites?: HeardSong[]; days: { day: string; heard: number; liked: number }[]; day: string | null; songs: HeardSong[] }
/** A part of the scene the pointer can touch, and what it does there, in points of the page. */
export interface Area { x: number; y: number; w: number; h: number }
export type Hand = { kind: "over" | "down" | "drag" | "up" | "out" | "roll"; x: number; y: number; by: number }
  | { kind: "icons"; icons: [number, number, number, number][]; scale: number };
export type FileTool = "image" | "compress" | "upscale" | "edit" | "pdf" | "media" | "trim" | "text" | "zip" | "document";
export interface Cue { start: number; end: number; text: string }
export interface ImageOptions { background?: [number, number, number] | null; keepProfile?: boolean | null }
export interface FilePreset { label: string; action: FileAction }
export interface FileRequest { action: FileAction; result?: {job: number; index: number} }
export interface HeldFiles { inputs: FileInput[]; problems: string[]; folder: number | null }
export interface FileInput { mime: string; name: string; kind: string; group: "image" | "pdf" | "media" | "text" | "other"; bytes: number }
export interface FileInfo {
  cues?: Cue[];
  text?: string;
  size?: [number, number];
  picture?: string | null;
  pages?: number;
  av?: { seconds: number; hasAudio: boolean; video: [number, number] | null };
}
export interface FilePlan { local: boolean; cost: number; decoders: string[]; encoders: string[]; outputs: string[]; notes: string[] }
export type FileAction =
  | { action: "document_text" | "document_pdf" }
  | { action: "edit_text"; text: string }
  | { action: "edit_subtitle"; cues: Cue[]; format: "srt" | "vtt" | "txt" }
  | { action: "convert_image" | "convert_picture"; options?: ImageOptions; format: "png" | "jpeg" | "webp" | "heic"; quality: number; keepMetadata: boolean }
  | { action: "edit_image"; options?: ImageOptions; keepMetadata?: boolean; edit: { crop: { x: number; y: number; w: number; h: number } | null; turns: number; mirror: boolean; maxSide: number | null } }
  | { action: "upscale"; factor: number }
  | { action: "images_to_pdf" | "pdf_merge" | "zip" }
  | { action: "pdf_to_images"; format: "png" | "jpeg"; maxSide: number }
  | { action: "pdf_split"; ranges: string }
  | { action: "compress"; quality: number; maxSide?: number }
  | { action: "compress_image"; quality: number; maxSide: number }
  | { action: "export_media"; target: "flac" | "mp3" | "webm" }
  | { action: "convert_media"; target: "flac" | "mp3" | "webm" | "mp4" | "mp4_small" | "m4a" | "wav" }
  | { action: "trim_media"; start: number; end: number }
  | { action: "transcribe"; locale: string; format: "srt" | "vtt" | "txt" }
  | { action: "convert_subtitle"; format: "srt" | "vtt" | "txt" };
export interface Job {
  steps: string[];
  log: Job["status"][];
  id: number;
  kind: string;
  title: string;
  status: "queued" | "running" | "cancelling" | "succeeded" | "failed" | "partial";
  progress: number | null;
  result: { sourcesUnchanged: boolean; made: { name: string; bytes: number; sha256: string; size: [number, number] | null }[]; inputBytes: number; outputBytes: number; failures: { name: string; message: string }[] } | null;
  error: string | null;
  milliseconds: number | null;
}

interface Commands {
  "shot.auto": [{ enabled?: boolean }, boolean];
  "shot.folder": [Record<string, never>, Record<string, never>];
  "shot.image": [{ id?: number }, { saved: boolean; failure: string | null; id: number; url: string; width: number; height: number; scale: number }];
  "shot.apply": [{ id: number; png: string }, { id: number; copied: boolean }]; "shot.copy": [{ id: number }, Record<string, never>];
  "shot.reveal": [{ id: number }, Record<string, never>]; "shot.delete": [{ id: number }, Record<string, never>];
  "shot.save": [{ id: number }, { name: string }]; "shot.text": [{ id: number }, { text: string }];
  "shot.start": [{ mode: "area" | "screen" }, Record<string, never>]; "shot.close": [{ id: number }, Record<string, never>];
  "media.status": [{ card?: boolean }, AmbientState];
  "media.control": [{ player?: PlayerId; action: "play_pause" | "next" | "previous" }, AmbientState];
  "media.connect": [{ player: PlayerId; connected: boolean }, AmbientState];
  "media.like": [{ on: boolean }, AmbientState];
  "media.playlists": [Record<string, never>, Playlist[]];
  "media.add": [{ playlist: string }, { outcome: "new" | "already" }];
  "media.heard": [{ limit: number }, HeardSong[]];
  "media.archive": [{ day?: string }, SongArchive];
  "media.copy_day": [{ day: string }, { copied: number }];
  "media.play": [{ id: number }, AmbientState];
  "media.forget": [Record<string, never>, { removed: number }];
  "ambient.areas": [{ areas: Area[];remote?: Area;ready?:boolean }, null];
  "media.seek": [{ seconds: number }, AmbientState];
  "ambient.set": [Partial<Omit<AmbientState["prefs"], "connected" | "hasPhoto">>, AmbientState];
  "ambient.toggle": [Record<string, never>, AmbientState];
  "ambient.photo": [{ remove: boolean }, AmbientState];
  "drop.toggle": [Record<string, never>, { visible: boolean }];
  "drop.open": [{ open: boolean }, null];
  "files.preferences": [Record<string, never>, { order: FileTool[]; last: Partial<Record<string, FileAction>>; presets: FilePreset[] }];
  "files.presets": [{ presets: FilePreset[] }, FilePreset[]];
  "files.order": [{ tools: FileTool[] }, FileTool[]];
  "files.confirm_folder": [{ folder: number }, HeldFiles];
  "files.preview": [{index: number; history: FileAction[]; step: number}, {mime: string; data: string; bytes: number; size: [number, number] | null}];
  "files.cues": [{ index: number; job?: number }, Cue[]];
  "files.current": [Record<string, never>, HeldFiles];
  "files.clear": [Record<string, never>, null];
  "files.pick": [Record<string, never>, HeldFiles];
  "files.from_selection": [Record<string, never>, null];
  "files.plan": [FileRequest, FilePlan];
  "files.enqueue": [FileRequest, { job: number }];
  "files.describe": [{ index: number; job?: number; page?: number; text?: boolean; cues?: boolean; edit?: Extract<FileAction, {action: "edit_image"}>["edit"]; options?: ImageOptions }, FileInfo];
  "jobs.list": [Record<string, never>, Job[]];
  "jobs.cancel": [{ job: number }, null];
  "jobs.retry": [{ job: number }, { job: number }];
  "jobs.clear": [Record<string, never>, Job[]];
  "jobs.reveal": [{ job: number }, null];
  "keys.status": [Record<string, never>, { enabled: boolean; active: boolean }];
  "keys.sample": [Record<string, never>, null];
  "keys.sample_state": [Record<string, never>, { of: number; here: number } | null];
  "control.get": [Record<string, never>, { audio: Audio | null; audioError: string | null; brightness: Brightness[] | null; brightnessError: string | null; minBrightness: number; displayId: string | null }];
  "control.set": [
    { target: "volume"; level: number } | { target: "mute"; muted: boolean } | { target: "brightness"; displayId: string; level: number },
    { audio?: Audio; displayId?: string; level?: number },
  ];
  "palette.toggle": [Record<string, never>, { visible: boolean }];
  "quick.toggle": [{ page: "dial" | "slider" }, { visible: boolean }];
  "selection.context": [Record<string, never>, SelectionContext];
  "selection.run": [{ action: string }, { message: string }];
  "apps.recent": [Record<string, never>, string[]];
  "links.list": [Record<string, never>, Link[]];
  "links.add": [{ label: string; url: string }, Link[]];
  "links.add_file": [{ folder: boolean }, Link[]];
  "links.remove": [{ id: string }, Link[]];
  "links.open": [{ id: string }, null];
  "window.list": [Record<string, never>, WindowInfo[]];
  "window.here": [Record<string, never>, { displayId: string; screens: number }];
  "window.foreground": [Record<string, never>, WindowInfo | null];
  "window.activate": [{ id: string }, null];
  "window.minimize": [{ id: string | null; minimized: boolean }, WindowInfo];
  "window.close": [{ id: string }, null];
  "window.snap": [{ id: string | null; preset: Preset }, PlaceReport];
  "window.preview": [{ id: string | null; preset: Preset | null }, { x: number; y: number; w: number; h: number } | null];
  "desktop.step": [{ direction: "previous" | "next" }, null];
  "window.restore": [{ id: string | null }, PlaceReport];
  "window.next_display": [{ id: string | null }, PlaceReport];
  "window.register_edge_slot": [{ id: string | null; edge: Edge; width: number; fold: Slot["fold"] }, Slot];
  "window.recall_slot": [{ slot: number }, PlaceReport];
  "window.fold_slot": [{ slot: number }, null];
  "window.release_slot": [{ slot: number }, null];
  "items.list": [{ kind: ItemKind; today: string; query: string | null; deleted?: boolean }, ItemOf[ItemKind][]];
  "items.put": [{ kind: ItemKind; id: string | null; body: Record<string, unknown> }, string];
  "items.delete": [{ id: string }, null];
  "items.restore": [{ id: string }, null];
  "items.erase": [{ id: string; onlyEmpty?: boolean; onlyDeleted?: boolean }, { removed: boolean }];
  "items.order": [{ kind: ItemKind; ids: string[] }, null];
  "notes.clear_deleted": [Record<string, never>, { removed: number }];
  "notes.export": [Record<string, never>, { saved: boolean; count?: number }];
  "calc.run": [{ text: string }, { value: string; unit: string | null; from: string | null }];
  "focus.today": [{ today: string; tomorrow: string; until?: string }, TodayState];
  "agenda.connect": [{ what: "calendar" | "reminders"; on: boolean }, TodayState["agenda"]];
  "agenda.add": [{ title: string; day: string; start: string | null; end: string | null }, { id: string; calendar: boolean }];
  "agenda.remove": [{ id: string }, null];
  "reminders.list": [Record<string, never>, Reminder[]];
  "reminders.add": [{ title: string; day: string | null; time: string | null }, string];
  "reminders.tick": [{ id: string; done: boolean }, null];
  "reminders.remove": [{ id: string }, null];
  "focus.layout": [{ widgets: { id: string; size: CardSize }[] }, null];
  "weather.place": [{ name: string }, WeatherView | null];
  "weather.get": [Record<string, never>, WeatherView | null];
  "pager.list": [Record<string, never>, PagerPage[]];
  "pager.dismiss": [{ id: number | null }, PagerPage[]];
  "pager.open": [{ id: number }, null];
  "calendar.add": [Record<string, never>, { added: boolean }];
  "calendar.link": [{ address: string }, { name: string }];
  "calendar.unlink": [{ id: string }, null];
  "calendar.remove": [{ index: number }, null];
  "guard.set": [TodayState["guard"], TodayState["guard"]];
  "guard.answer": [{ choice: "code"; code: string } | { choice: "anyway" } | { choice: "leave" }, null];
  "usage.set": [{ on: boolean; excluded: string[]; keep: number }, null];
  "usage.report": [{ days: number }, UsageReport];
  "usage.clear": [Record<string, never>, null];
  "projects.list": [Record<string, never>, { os: string; snapshotReason: string | null; projects: Project[] }];
  "projects.save": [{ id: string | null; name: string; color: string; note: string; archived: boolean; refs: ProjectRef[]; tags: string[]; preferred: boolean; autoSave: boolean }, Project];
  "projects.follow": [{ on: boolean | null }, Following];
  "projects.delete": [{ id: string }, null];
  "projects.undelete": [{ id: string }, null];
  "projects.pick": [{ folder: boolean }, ProjectRef[]];
  "projects.snapshot": [{ id: string; apps?: string[]; tabs: boolean }, Project | TabReview];
  "projects.approve": [{ token: string; chosen: number[] | null }, Project | null];
  "projects.plan": [{ id: string }, { steps: PlanStep[]; windows: number }];
  "projects.restore": [{ id: string; chosen: number[]; windows: boolean }, RestoreReport];
  "projects.undo_places": [Record<string, never>, { restored: number; of: number }];
  "projects.export": [{ ids: string[] }, { saved: boolean; count?: number }];
  "projects.open_file": [Record<string, never>, { id: string; name: string; merge: Merge }[]];
  "projects.accept": [{ ids: string[] }, { count: number }];
  "projects.suggest": [Record<string, never>, Suggestion[]];
  "projects.refuse": [{ id: string }, null];
  "recall.capture":[Record<string,never>,{id:number;image:string}];
 "recall.capture_decide":[{id:number;save:boolean},boolean];
 "recall.status": [Record<string, never>, RecallState];
  "recall.project": [{id:number;project:string|null},null];
  "recall.search": [{vector?:boolean;project?:string|null; query: string; kind: RecallItem["kind"] | null; days: number | null; limit: number }, RecallItem[]];
  "recall.use": [{ id: number; open: boolean }, null];
  "recall.delete": [{ id: number }, null];
  "recall.clear": [Record<string, never>, { count: number }];
  "recall.migrate":[Record<string,never>,boolean];
 "recall.rebuild": [Record<string, never>, { count: number }];
  "recall.set": [RecallState["prefs"], RecallState];
  "recall.preview_limit": [{ megabytes?:number; days: number }, { count: number }];
  "recall.add_files": [Record<string, never>, { count: number }];
  "recall.export": [Record<string, never>, { saved: boolean; count?: number }];
  "share.identify": [Record<string,never>,null];
  "share.status": [Record<string, never>, ShareState];
  "share.look": [{ on: boolean }, ShareState];
  "share.pair": [{ place: string }, null];
  "share.answer": [{ code: string; yes: boolean }, null];
  "share.set": [{ id: string; clipboard?: boolean; ask?: boolean; hands?: boolean; side?: number; pressure?: number; position?:[number,number] }, ShareState];
  "share.tablet": [{on:boolean;clipboard:boolean;portrait:boolean},ShareState];
  "share.drive": [{ id: string }, null];
  "share.let_go": [Record<string, never>, null];
  "share.forget": [{ id: string }, ShareState];
  "share.send": [{ id: string; what: "pick" | "pick_folder" | "dropped" | "held" | "selected" | "clipboard" }, { sent: number }];
  "share.cancel": [{ id: number }, null];
  "share.clear": [Record<string, never>, null];
  "share.reveal": [{ id: number }, null];
  "share.inbox": [Record<string, never>, ShareState];
  "find.status": [Record<string, never>, FindStatus];
  "find.set": [{ on?: boolean; scope?: FindStatus["scope"]; without?: string }, FindStatus];
  "find.folder": [Record<string, never>, FindStatus];
  "find.search": [{ text: string; limit: number }, Found];
  "find.open": [{ turn: number; at: number; reveal: boolean }, null];
  "space.disk": [Record<string, never>, Disk];
  "space.read": [{ what: "disk" | "home" | "folder" }, { started: boolean }];
  "space.close": [Record<string, never>, null];
  "space.look": [{ id: number }, SpaceView];
  "space.spare": [Record<string, never>, Spare[]];
  "space.reveal": [{ id: number }, null];
  "space.compare": [Record<string, never>, null];
  "space.stop": [Record<string, never>, null];
  "space.twins": [Record<string, never>, Twins[] | null];
  "space.move": [{ ids: number[]; twins?: boolean }, { moved: number; size: number; failed: [string, string][] }];
  "space.trash": [Record<string, never>, null];
  "atlas.search": [{ text: string; kinds: (AtlasItem["kind"]|"folder")[]; tags: string[]; collection: string | null; project: string | null; minRating: number; sort: "newest" | "title" | "rating" }, AtlasView];
  "atlas.remap":[{old:string},number];
 "atlas.files":[{ids:string[]},null];
 "atlas.folder":[Record<string,never>,{ added:number;already:number;failed:[string,string][] }];
 "atlas.add": [{copy?:boolean}, { added: number; already: number; failed: [string, string][] }];
  "atlas.add_link": [{ url: string; title: string }, null];
  "atlas.edit": [{ ids: string[]; title?: string; note?: string; rating?: number; addTags?: string[]; removeTags?: string[]; addCollections?: string[]; removeCollections?: string[]; addProjects?: string[]; removeProjects?: string[] }, null];
  "atlas.remove": [{ ids: string[] }, null];
  "atlas.thumb": [{ id: string; side: number }, { image?: string; wave?: number[] } | null];
  "atlas.open": [{ id: string; reveal: boolean }, null];
  "atlas.refresh": [{ id: string }, AtlasItem];
  "atlas.find_moved": [Record<string, never>, { found: number; missing: number }];
  "atlas.export": [{ ids: string[]; sheet: boolean }, { saved: boolean; count?: number }];
  "flow.rules": [Record<string, never>, FlowRule[]];
  "flow.pick_folder": [Record<string, never>, { path: string; name: string } | null];
  "flow.save": [{ id: string | null; name: string; folder: string; conditions: FlowCondition[]; action: FlowAction }, string];
  "flow.delete": [{ id: string }, null];
  "flow.preview": [{ id: string }, FlowStep[]];
  "flow.run": [{ id: string; files: string[]; expected?:FlowStep[] }, FlowResult];
  "flow.enable": [{ id: string; on: boolean }, null];
  "flow.retry":[{batch:number},{id:string;name:string;steps:FlowStep[];files:string[]}];
 "flow.cancel":[{id:string},null];
  "flow.history": [Record<string, never>, FlowBatch[]];
  "flow.undo": [{ batch: number }, { restored: number; failed: [string, string][] }];
  "flow.similar":[Record<string,never>,string[][]];
  "flow.duplicates": [Record<string, never>, { size: number; files: { path: string; name: string; folder: string }[] }[] | null];
  "flow.trash": [{ files: string[] }, { trashed: number; failed: [string, string][] }];
  "flow.names": [Record<string, never>, { from: string; name: string; to: string | null }[]];
  "flow.rename": [{ from: string; to: string;copy?:boolean }, FlowResult];
  "workflow.list": [Record<string, never>, OperatorState];
  "workflow.save": [{ id: string | null; name: string; trigger: Trigger; nodes: WorkflowNode[] }, string];
  "workflow.delete": [{ id: string }, null];
  "workflow.enable": [{ id: string; on: boolean }, null];
  "workflow.preview": [{ id: string }, { ticket:number; steps: { id: string; label: string; holdsNow: boolean | null }[]; reach: string[] }];
  "workflow.run": [{ id: string;ticket?:number }, WorkflowRun];
  "workflow.retry": [{ run: number }, WorkflowRun];
  "workflow.stop": [{ id: string }, null];
  "workflow.undo": [{ run: number }, { restored: number; failed: number }];
  "workflow.refuse_habit": [{ id: string }, null];
  "script.pick": [Record<string, never>, { path: string; name: string; sha256: string; text: string | null; executable: boolean } | null];
  "script.allow": [{ name: string; path: string; sha256: string; args: string[]; folder: string | null; network: boolean; seconds: number }, null];
  "script.forbid": [{ id: string }, null];
  "bureau.state": [Record<string, never>, BureauState];
  "bureau.add": [Record<string, never>, { problems: [string, string][] }];
  "bureau.remove": [{ ids: number[] }, null];
  "bureau.page": [{id:number;page:number},{width:number;height:number;count:number;digest:string;pixels:number[]}];
  "bureau.folder": [{name:string;project:string;date:string},{problems:[string,string][]}];
  "bureau.draft": [{ticket:number},AiReady];
  "bureau.review": [{ids:number[];schema:TableSchema;letters:boolean;input:BureauInput;retry?:number;file?:number},BureauReview];
  "bureau.look": [{ input?:BureauInput; id: number; letters: boolean; kinds: PiiKind[]; words: string[] }, PaperView];
  "bureau.headings": [{ input?:BureauInput; ids: number[] }, [string, number][]];
  "bureau.run": [{ input?:BureauInput; ids: number[]; work: BureauWork }, number[]];
  "bureau.cancel": [{ job: number }, null];
  "bureau.retry": [{ job: number }, number];
  "bureau.clear": [Record<string, never>, null];
  "bureau.reveal": [{ job: number }, null];
  "data.export": [Record<string, never>, { saved: boolean }];
  "data.erase": [{ confirm: string }, null];
  "ai.status": [Record<string, never>, AiStatus];
  "ai.configure": [AiStatus["prefs"], AiStatus];
  "ai.key": [{ key: string | null }, AiStatus];
  "ai.prepare": [{ instruction: string; paper: number; words: string[] }, AiReady];
  "ai.shown": [{ ticket: number; on: boolean }, null];
  "ai.send": [{ ticket: number }, { text: string; cut: boolean; tokensIn: number; tokensOut: number }];
  "flow.pick_file": [Record<string, never>, { path: string; name: string } | null];
  "remote.status": [Record<string, never>, RemoteState];
  "remote.listen": [{ on: boolean }, RemoteState];
  "remote.invite": [Record<string, never>, { svg: string; text: string; seconds: number; at: string }];
  "remote.answer": [{ allow: boolean; code: string; scopes: RemoteScope[] }, null];
  "remote.scopes": [{ id: string; scopes: RemoteScope[] }, RemoteState];
  "remote.revoke": [{ id: string; scopes: null }, RemoteState];
  "remote.revoke_all": [Record<string, never>, RemoteState];
  "alarm.state": [Record<string, never>, AlarmState];
  "alarm.stop": [{ token?: number }, AlarmState];
  "alarm.snooze": [{ token?: number; minutes?: number }, AlarmState];
  "tile.open": [{ tile: string; x: number; y: number; w: number; h: number }, { open: boolean; width?: number }];
  "pomodoro.control": [{ action: "view" | "start" | "toggle" | "skip" | "save" | "reset"; settings?: Cycle["settings"] }, Cycle];
  "timer.view": [Record<string, never>, TimerView];
  "timer.start": [{ plan: TimerPlan }, TimerView];
  "timer.pause": [Record<string, never>, TimerView];
  "timer.resume": [Record<string, never>, TimerView];
  "timer.reset": [Record<string, never>, TimerView];
  "spend.probe": [{ codex?: "install" | "retry" | "login" | "claudeinstall" | "geminiinstall" | "claudeusage" | "codexusage" | "geminiusage" | "geminirefresh" }, string];
  "spend.get": [Record<string, never>, Spend];
  "spend.set": [Spend["prefs"], Spend["prefs"]];
  "agent.status": [Record<string, never>, AgentState];
  "agent.connect": [{ connected: boolean }, AgentState];
  "agent.notify": [{ on: boolean }, AgentState];
  "agent.detail": [{ on: boolean }, AgentState];
  "agent.open": [{ id: string }, null];
  "menubar.get": [Record<string, never>, MenubarState];
  "menubar.set": [MenubarPrefs, MenubarState];
  "bar.get": [Record<string, never>, BarPrefs];
  "bar.set": [Partial<BarPrefs>, BarPrefs];
  "ask.get": [Record<string, never>, { id: number; title: string; lines: string[]; more: number; yes: string } | null];
  "ask.answer": [{ id: number; yes: boolean }, null];
  "quick.tear": [Record<string, never>, null];
  "quick.switch": [{ target: Slider["target"] }, null];
  "corners.get": [Record<string, never>, Corners];
  "corners.set": [Corners, Corners];
  "corners.try": [{ id: string }, null];
  "today.wish": [Record<string, never>, { memo: boolean }];
  "touch.tick": [{ strong: boolean }, null];
  "ring.get": [Record<string, never>, RingView];
  "ring.set": [RingView["prefs"], RingView];
  "ring.run": [{ slice: string | null; deed: string | null; to?: string }, null];
  "gestures.get": [Record<string, never>, Gestures];
  "gestures.set": [Gestures, Gestures];
  "gestures.taken": [Record<string, never>, boolean];
  "pip.get": [Record<string, never>, { card: string | null; size: number; side?: "left" | "right" | null }];
  "pip.set": [{ card?: string; size?: number }, { card: string | null; size: number; side?: "left" | "right" | null }];
  "pip.flow": [Record<string, never>, Flow | null];
  "pip.drag": [Record<string, never>, null];
  "tray.count": [Record<string, never>, number];
  "tray.list": [{ shots: boolean }, {path:string; image:string|null}[]];
  "tray.act": [{ shots:boolean; path:string; what:"open"|"reveal"|"drag"|"copy"|"remove"|"convert" }, null];
  "shelf.fit": [{ target?:number[]; width: number; height: number }, { room: number; visible: boolean }];
  "shelf.items": [Record<string, never>, ShelfItem[]];
  "shelf.icon": [{ at: number }, string | null];
  "shelf.press": [{ at: number; name: string; what: "open" | "float" | "hide" | "quit" | "reveal" | "menu" }, null];
  "shelf.hold": [{ on: boolean }, null];
  "shelf.menu": [Record<string, never>, { remove: boolean }];
  "shelf.load": [Record<string, never>, Load | null];
  "over.list": [Record<string, never>, OverState];
  "over.attach": [{ id: string | null }, OverState];
  "over.open_app": [{ id: string }, OverState];
  "over.show": [{ slot: number }, OverState];
  "over.toggle": [Record<string, never>, OverState];
  "over.next": [Record<string, never>, OverState];
  "over.remove": [{ slot: number }, OverState];
  "window.release_all_slots": [Record<string, never>, unknown];
  "window.slots": [Record<string, never>, { slots: Slot[]; pendingRecovery: number }];
  "window.recover": [Record<string, never>, ItemReport[]];
  "layout.list": [Record<string, never>, Layout[]];
  "layout.save": [{ name: string }, Layout];
  "layout.restore": [{ id: string; launch?: boolean }, ItemReport[]];
  "layout.delete": [{ id: string }, null];
  "apps.list": [Record<string, never>, AppInfo[]];
  "apps.launch": [{ id: string }, { asked: true } | null];
  "apps.icon": [{ id: string }, string];
  "dock.get": [Record<string, never>, string[]];
  "dock.set": [{ ids: string[] }, string[]];
  "slide.get": [Record<string, never>, SlidePrefs & { slider: Slider }];
  "slide.set": [Partial<Omit<SlidePrefs, "floating">>, SlidePrefs];
  "slide.pin": [Record<string, never>, SlidePrefs];
  "slide.hide": [Record<string, never>, null];
  "iphone.get": [Record<string, never>, Iphone];
  "iphone.set": [{ actual?: boolean; on?: boolean; screen?: boolean; words?: boolean }, Iphone];
  "iphone.disconnect": [Record<string, never>, null];
  "iphone.open": [Record<string, never>, null];
  "iphone.learn": [Record<string, never>, null];
  "near.check": [Record<string, never>, PhoneSetup];
  "near.setup": [{ action: "apple" | "launch" | "receiver" | "image" | "installer" | "features" }, null];
  "near.get": [Record<string, never>, NearState];
  "near.pair": [Record<string, never>, NearState];
  "airdrop.get": [Record<string, never>, AirDrop];
  "airdrop.set": [{ on: boolean }, AirDrop];
  "airdrop.always": [{ on: boolean }, AirDrop];
  "airdrop.setup": [Record<string, never>, AirDrop];
  "airdrop.air": [{ on?: boolean }, AirDrop];
  "airdrop.release": [Record<string, never>, AirDrop];
  "airdrop.look": [Record<string, never>, { name: string; at: string }[]];
  "airdrop.give": [{ at: string; found?: { turn: number; at: number } }, null];
  "airdrop.send": [{ at: string }, { sent: boolean | null }];
  "iphone.direct": [Record<string, never>, DirectState];
  "iphone.set_direct": [{ on: boolean }, DirectState];
  "pad.get": [Record<string, never>, PadState];
  "pad.start": [Record<string, never>, PadState];
  "pad.stop": [Record<string, never>, PadState];
  "pad.next": [Record<string, never>, null];
  "iphone.later": [Record<string, never>, null];
  "iphone.hush": [{ app: string; name: string; quiet: boolean }, Iphone];
  "iphone.devices": [Record<string, never>, AppleDevice[]];
  "iphone.choose": [{ id: string }, Iphone];
  "iphone.copy": [{ uid: number }, null];
  "iphone.drive": [{ on: boolean }, null];
  "iphone.act": [{ uid: number; yes: boolean }, null];
  "taskbar.get": [Record<string, never>, Taskbar];
  "taskbar.set": [{ edge?: Taskbar["edge"]; hides?: boolean; thin?: boolean }, Taskbar];
  "shelf.flow": [Record<string, never>, Flow | null];
  "edge.nub": [Record<string, never>, NubState | null];
  "keys.special": [{ poll?: boolean }, SpecialKeys | number | null];
  "keys.set_special": [{ row?: SpecialKeys["row"]; change?: KeyChange }, SpecialKeys | number | null];
  "meter.now": [Record<string, never>, MeterView];
  "meter.covers": [{ pinned?: boolean; boxes: [number, number, number, number][] }, null];
  "meter.under": [Record<string, never>, boolean];
  "meter.tell": [MeterTell, null];
  "meter.grab": [{ x: number; y: number }, null];
  "brightness.step": [{ up: boolean }, null];
  "tour.greeting": [{ show: boolean }, null];
  "hud.now": [Record<string, never>, HudSign | null];
  "menu.flow": [Record<string, never>, MenuFlow | null];
  "menu.size": [{ turn: number; size: { w: number; h: number; sub: readonly [number, number, number] | null } }, null];
  "menu.pick": [{ turn: number; id: string | null }, null];
  "rim.flow": [Record<string, never>, RimFlow | null];
  "rim.covers": [{ turn: number }, null];
  "rim.open": [{ on: boolean; half?: number }, null];
  "over.tool": [{ what: string }, OverState];
  "slide.flow": [Record<string, never>, Flow | null];
  "air.ask": [Record<string, never>, AirDrop | null];
  "air.tell": [{ turn: number; what: string }, null];
  "note.ask": [Record<string, never>, Said | null];
  "note.tell": [{ turn: number; button?: number; over?: boolean }, null];
  "slide.drag": [{ page?: string; width?: number; save?: boolean }, null];
  "slide.toggle": [{ page?: string }, { visible: boolean }];
  "app.status": [Record<string, never>, Status];
  "app.pause": [{ paused: boolean }, { paused: boolean }];
  "app.quit": [Record<string, never>, null];
  "capabilities.snapshot": [Record<string, never>, Capability[]];
  "permissions.open": [{ id: string }, null];
  "surface.show": [{ page?: string }, { visible: boolean }];
  "surface.hide": [Record<string, never>, { visible: boolean }];
  "surface.minimize": [Record<string, never>, null];
  "surface.grow": [Record<string, never>, null];
  "settings.get": [Record<string, never>, Settings];
  "settings.set": [{ key: keyof Settings; value: string }, Settings];
  "update.check": [Record<string, never>, { current: string; version: string | null; notes: string | null }];
  "update.install": [Record<string, never>, null];
  "login.get": [Record<string, never>, { enabled: boolean }];
  "login.set": [{ enabled: boolean }, { enabled: boolean }];
  "modules.list": [Record<string, never>, Module[]];
  "modules.set": [{ id: string; enabled: boolean }, { id: string; enabled: boolean }];
  "hotkeys.list": [Record<string, never>, Hotkey[]];
  "hotkeys.set": [{ action: string; accelerator: string | null }, Hotkey[]];
  "activity.list": [{ limit: number }, LedgerRow[]];
  "activity.clear": [Record<string, never>, { removed: number }];
  "diag.painted": [{ framesWhileHidden: number }, null];
}

export class CommandError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

type Reply<T> = { ok: true; value: T } | { ok: false; code: string; message: string };

export async function call<K extends keyof Commands>(command: K, args: Commands[K][0]): Promise<Commands[K][1]> {
  const reply = await invoke<Reply<Commands[K][1]>>("dispatch", {
    request: { schemaVersion: 1, requestId: crypto.randomUUID(), command, args, source: "local-ui" },
  });
  if (!reply.ok) throw new CommandError(reply.code, reply.message);
  return reply.value;
}

export interface AppEvent {
  type: string;
  revision: number;
  payload: unknown;
}

/** `onGap` runs when an event was missed, so the caller can reload its snapshot. */
export async function subscribe(handler: (e: AppEvent) => void, onGap: () => void): Promise<() => void> {
  let last = 0;
  return listen<AppEvent>("ol:event", ({ payload }) => {
    if (last && payload.revision !== last + 1) onGap();
    last = payload.revision;
    handler(payload);
  });
}

/** How loud the music is right now, about thirty times a second while a scene follows it. */
export async function hearSound(handler: (levels: number[]) => void): Promise<() => void> {
  return listen<number[]>("ol:sound", (e) => handler(e.payload));
}

export async function hearHand(handler: (hand: Hand) => void): Promise<() => void> {
  return listen<Hand>("ol:hand", (e) => handler(e.payload));
}

/** Each action is one word, or "app:", "workflow:" or "project:" with what is meant. `rest` is for a finger that stays. */
export type Corners = { on: boolean; rest: boolean; rests: string[] } & Record<"tl" | "tr" | "bl" | "br", string>;
export type DialJob = "volume" | "brightness" | "timer" | "tracks" | "desktops";
export interface RingView {
  prefs: { on: boolean; items: string[] };
  about: { folder?: boolean; kind: "none" | "files" | "text"; count: number; name: string | null };
  off: Record<"file" | "atlas" | "focus", boolean>;
  /** Other computers of the user that files could go to. */
  peers: { id: string; name: string; linked: boolean }[];
}
export interface Gestures { on: boolean; outside: boolean; down: boolean; sides: boolean; aside: boolean }

export interface TabReview { token: string; tabs: ProjectRef[]; warnings: string[] }
