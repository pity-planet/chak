/** Workflows as the host tells them. Every word about a step or its start comes from there, so none are made up here. */
import type { OperatorState, Trigger, Work, WorkflowRow, WorkflowRun } from "../lib/api";
import type { Pic } from "../look/Pix.svelte";

export interface Run extends Omit<WorkflowRun, "steps"> { steps: (WorkflowRun["steps"][number] & { words: string })[] }
export interface Page extends Omit<OperatorState, "workflows" | "runs" | "scripts"> {
  os: string;
  workflows: (WorkflowRow & { when: string; steps: string[] })[];
  runs: Run[];
  scripts: (OperatorState["scripts"][number] & { bounds: string })[];
  /** What can be picked for a kind of input: how it is stored, and its name. */
  choices: Record<string, [string, string][]>;
}
export interface Plan { id: string; ticket: number; reach: string[]; steps: { id: string; label: string; lines: string[]; holdsNow: boolean | null }[] }
export interface Draft { id: string | null; name: string; trigger: Trigger; steps: Work[] }

export const ALL = [true, true, true, true, true, true, true];
export const clock = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
export const minutes = (t: string) => { const [h, m] = t.split(":").map(Number); return (h ?? 0) * 60 + (m ?? 0); };

/** A sign for every start, step and way to go. What is new has the general one until it gets its own. */
export const STARTS: Record<Trigger["kind"], Pic> = { manual: "play", daily: "clock", hotkey: "calc", folder: "stack", timer_done: "timer", agent_waiting: "agent", app: "grid" };
const SIGNS: Record<string, Pic> = {
  "app.open": "grid", "app.float": "beside", "window.place": "windows", "window.restore": "recall", "desktop.step": "right", "os.shortcut": "calc", "volume.set": "volume", "timer.start": "timer",
  "media.control": "music", "note.add": "notes", "check.add": "checks", "project.open": "layouts", "files.tidy": "list", "http.get": "pager", "link.open": "out",
  if_time: "clock", if_weekday: "schedule", if_app: "grid", wait: "progress", script: "chip", ai: "agent",
};
const WAYS: Record<string, Pic> = {
  "desktop.step previous": "left", "os.shortcut previous": "left", "os.shortcut next": "right", "os.shortcut play_pause": "play",
  "media.control play_pause": "play", "media.control next": "next", "media.control previous": "back",
};
export const signOf = (kind: string): Pic => SIGNS[kind] ?? "chip";
export const sign = (w: Work): Pic => (w.kind === "do" ? WAYS[`${w.action} ${Object.values(w.args)[0]}`] ?? signOf(w.action) : signOf(w.kind));
/** The app a step is about, which has a picture of its own. */
export const appOf = (w: Work): string => (w.kind === "if_app" ? w.id : w.kind === "do" ? String(w.args["app"] ?? "") : "");
