/** The only way to the outside: commands of the phone app itself. */
import { problem } from "./controls";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AgentSession, TimerPlan, TimerView as CurrentTimer } from "../../src/lib/api";

export type { AgentSession, TimerPlan };
/** Remote controls can still display a previously paired host's pre-migration timer. */
export type TimerView = Omit<CurrentTimer,"plan"> & {
  plan: CurrentTimer["plan"] | { kind:"pomodoro"; workSeconds:number; restSeconds:number; rounds:number };
};
export type Link =
  | { state: "none" } | { state: "left" }
  | { state: "connecting" }
  | { state: "online"; ms: number }
  | { state: "offline"; why: string; retryIn: number }
  | { state: "refused"; why: string };
export interface PhoneState { computers: { name: string }[]; current: number; link: Link }
export interface Audio { device: string; level: number | null; muted: boolean | null }
export interface Screen { displayId: string; name: string; level: number | null }
export interface Controls { audio: Audio | null; audioError: string | null; brightness: Screen[] | null; brightnessError: string | null; minBrightness: number }
export interface Track { state: "playing" | "paused" | "stopped"; title: string; artist: string; album: string }
export interface HostState {
  name: string; paused: boolean; locked: boolean; timer: TimerView | null; control: Controls | null;
  battery: { percent: number; charging: boolean; plugged: boolean } | null;
  /** Null when the computer has no calendar module on. */
  schedule: { title: string; startUnix: number | null; allDay: boolean }[] | null;
  track: Track | null; media: boolean; agents: Omit<AgentSession, "appId">[];
}
export interface LauncherApp { id: string; name: string; running: boolean; icon: string | null }

export interface RemoteProject { id: string; name: string; color: string }

interface Commands {
  state: [Record<string, never>, HostState];
  "control.set": [{ target: "volume"; level: number } | { target: "mute"; muted: boolean } | { target: "brightness"; displayId: string; level: number }, { audio?: Audio; displayId?: string; level?: number }];
  "desktop.step": [{ direction: "previous" | "next" }, unknown];
  "window.snap": [{ id: null; preset: "left_half" | "right_half" | "maximize" | "center" }, { status: "exact" | "partial" | "refused" }];
  "launcher.list": [Record<string, never>, LauncherApp[]];
  "apps.launch": [{ id: string }, null];
  "projects.list": [Record<string, never>, RemoteProject[]];
  "projects.open": [{ id: string }, { opened: number; of: number }];
  "timer.start": [{ plan: TimerPlan }, TimerView];
  "timer.pause": [Record<string, never>, TimerView];
  "timer.resume": [Record<string, never>, TimerView];
  "timer.reset": [Record<string, never>, TimerView];
  "media.control": [{ action: "play_pause" | "next" | "previous" }, Track | null];
}

export const why = (e: unknown): string =>
  typeof e === "object" && e && "message" in e && typeof e.message === "string" ? problem(e.message) : "처리하지 못했습니다.";

export const ask = <C extends keyof Commands>(command: C, args: Commands[C][0]): Promise<Commands[C][1]> => invoke("phone_call", { command, args });
export const phone = {
  visible: (visible: boolean) => invoke<void>("phone_visible", { visible }),
  state: () => invoke<PhoneState>("phone_state"),
  pair: (code: string, name: string) => invoke<PhoneState>("phone_pair", { code, name }),
  use: (index: number) => invoke<PhoneState>("phone_use", { index }),
  leave: () => invoke<PhoneState>("phone_leave"),
  forget: (index: number) => invoke<PhoneState>("phone_forget", { index }),
};
export const onLink = (f: (l: Link) => void) => listen<Link>("phone:link", (e) => f(e.payload));
export const onCode = (f: (digits: string) => void) => listen<string>("phone:code", (e) => f(e.payload));
export const onNews = (f: (kind: string, payload: unknown) => void) => listen<{ kind: string; payload: unknown }>("phone:event", (e) => f(e.payload.kind, e.payload.payload));

export const hasCamera = /iPhone|iPad|Android/.test(navigator.userAgent);
export async function scan(): Promise<string> {
  const p = await invoke<{ camera: string }>("plugin:barcode-scanner|request_permissions");
  if (p.camera !== "granted") throw new Error("코드를 찍으려면 카메라 사용을 허용하세요. 아래에 코드를 붙여 넣어도 됩니다.");
  return (await invoke<{ content: string }>("plugin:barcode-scanner|scan", { formats: ["QR_CODE"], windowed: false })).content;
}
