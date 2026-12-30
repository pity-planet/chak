import type { Load, PlanStep, ProjectRef, Trigger } from "../lib/api";
import type { Pic } from "../look/Pix.svelte";
import type { Seat } from "./order";
const WINDOWS = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
/** Windows tells no app how hot the computer is, and a guess would be a lie. */
export const known = (t: string) => !(WINDOWS && t === "heat");
export const lists = {
  files: ["파일", "stack"], shots: ["스크린샷", "crop"], projects: ["프로젝트", "layouts"], runs: ["자동 실행", "play"]
} as const;
export type ListTile = keyof typeof lists;
export const TILES = [
  ["files", lists.files[0]], ["shots", lists.shots[0]], ["projects", lists.projects[0]], ["runs", lists.runs[0]],
  ["over","Slide Over"], ["memo", "메모"], ["calc", "계산기"],  ["gauges", "배터리와 메모리"], ["calendar", "달력"], ["battery", "배터리"], ["clock", "시계"], ["week", "이번 주"], ["weather", "날씨"], ["photo", "사진"], ["today", "오늘 일정"], ["focus", "타이머"], ["pomodoro", "뽀모도로"], ["sound", "배경 소리"], ["media", "음악"],
  ["cpu", "CPU 사용량"], ["memory", "메모리 사용량"], ["network", "네트워크 속도"], ["heat", "발열 상태"], ["busy", "CPU를 많이 쓰는 앱"], ["dock", WINDOWS ? "즐겨찾는 앱과 실행 중인 앱" : "macOS Dock의 앱과 휴지통"],
] as const;
export type Tile = (typeof TILES)[number][0] | "line";
/** The sign and the short name in the picture of the Dock, and how wide the tile stands there. */
export const FACES: Record<Exclude<Tile, "line">, readonly [Pic, string, number]> = {
  files: ["stack", "파일", 64], shots: ["crop", "스크린샷", 64], projects: ["layouts", "프로젝트", 64], runs: ["play", "자동 실행", 64], over: ["beside", "Slide Over", 72], memo: ["notes", "메모", 64], calc: ["calc", "계산기", 64],
  gauges: ["battery", "배터리·메모리", 92], calendar: ["schedule", "달력", 54], battery: ["battery", "배터리", 50], clock: ["clock", "시계", 84], week: ["schedule", "이번 주", 92], weather: ["weather", "날씨", 56], photo: ["today", "사진", 56], today: ["list", "오늘 일정", 104], focus: ["timer", "타이머", 72], pomodoro: ["timer", "뽀모도로", 112], sound: ["volume", "배경 소리", 72], media: ["music", "음악", 120],
  cpu: ["chip", "CPU", 64], memory: ["memory", "메모리", 64], network: ["usage", "네트워크", 72], heat: ["flame", "발열", 56], busy: ["search", "많이 쓰는 앱", 92], dock: ["dock", "앱과 휴지통", 150],
};
export const nameOf = (t: string) => (t === "line" ? "구분선" : (TILES.find(([id]) => id === t)?.[1] ?? t));
/** Tiles that need the computer's load, which is only read while one of them is seen. */
export const LOADED: readonly string[] = ["cpu", "memory", "network", "heat", "busy"];
export const HEAT = ["정상", "약간 높음", "높음", "매우 높음"] as const;

export const bytes = (n: number) => (n < 1000 ? `${Math.round(n)} B` : n < 1e6 ? `${Math.round(n / 1e3)} KB` : n < 1e9 ? `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB` : `${(n / 1e9).toFixed(1)} GB`);

/** A smooth line through the last values, newest at the right. `top` keeps quiet times from looking busy. */
export function curve(values: number[], width: number, height: number, top: number): string {
  if (values.length < 2) return "";
  const max = Math.max(top, ...values);
  const p = values.map((v, i) => [(i / (values.length - 1)) * width, height - (v / max) * height] as const);
  let d = `M${p[0]?.[0].toFixed(1)} ${p[0]?.[1].toFixed(1)}`;
  for (let i = 1; i < p.length; i++) {
    const a = p[i - 1], b = p[i];
    if (!a || !b) continue;
    const mid = (a[0] + b[0]) / 2;
    d += `C${mid.toFixed(1)} ${a[1].toFixed(1)} ${mid.toFixed(1)} ${b[1].toFixed(1)} ${b[0].toFixed(1)} ${b[1].toFixed(1)}`;
  }
  return d;
}
export interface Past { cpu: number[]; memory: number[]; down: number[]; up: number[]; heat: number[] }
export const EMPTY: Past = { cpu: [], memory: [], down: [], up: [], heat: [] };
export const LENGTH = 30;
export function add(past: Past, l: Load): Past {
  const put = (list: number[], v: number) => [...list, v].slice(-LENGTH);
  return { cpu: put(past.cpu, l.cpu), memory: put(past.memory, l.memoryUsed / l.memoryTotal), down: put(past.down, l.down), up: put(past.up, l.up), heat: put(past.heat, l.heat) };
}
/** Lines only make sense between two tiles. */
export function tidy(list: readonly Tile[], has: (t: Tile) => boolean): Seat[] {
  const out: Seat[] = [];
  list.forEach((t, at) => { if (t === "line" ? out.length && out.at(-1)?.t !== "line" : has(t)) out.push({ t, at }); });
  if (out.at(-1)?.t === "line") out.pop();
  return out;
}

/** Where something in the scaled Dock is in the window. WebKit measures inside a scaled element in the points from before
    the scaling, Chromium in those of the window; what was laid out as `laid` points wide tells them apart. */
export function inWindow(r: { left: number; top: number; width: number; height: number }, laid: number, zoom: number) {
  const k = Math.abs(r.width - laid) <= Math.abs(r.width - laid * zoom) ? zoom : 1;
  return { x: r.left * k, y: r.top * k, w: r.width * k, h: r.height * k };
}

export function manual(row: { workflow: { trigger: Trigger } }) {
  return row.workflow.trigger.kind === "manual";
}

export function availableSteps(steps: PlanStep[], refs: Pick<ProjectRef, "snapshotApp">[], limited: boolean) {
  return steps.filter(s => (s.state === "ready" || s.state === "open") && !(limited && refs[s.index]?.snapshotApp))
    .map(s => s.index);
}
