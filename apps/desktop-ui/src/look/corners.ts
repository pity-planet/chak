import { filterBy } from "../lib/search";
import type { Pic } from "./Pix.svelte";

/** What a corner of the trackpad can do: word of the host, name, picture, group. */
const DEEDS: readonly (readonly [string, string, Pic, string])[] = [
  ["shot", "스크린샷", "crop", "화면"],
  ["shot_full", "전체 화면 스크린샷", "rect", "화면"],
  ["windows", "모든 창 보기", "windows", "화면"],
  ["app_windows", "현재 앱의 창 보기", "stack", "화면"],
  ["desktop", "바탕화면 보기", "home", "화면"],
  ["brighter", "화면 밝게", "brightness", "화면"],
  ["darker", "화면 어둡게", "minus", "화면"],
  ["dark", "다크 모드", "moon", "화면"],
  ["awake", "잠들지 않기", "awake", "화면"],
  ["display", "화면 끄기", "rect", "화면"],
  ["lock", "화면 잠금", "guard", "화면"],
  ["sleep", "잠자기", "moon", "화면"],
  ["mute", "음소거", "mute", "소리"],
  ["mic", "마이크 끄기", "mic", "소리"],
  ["louder", "음량 올리기", "volume", "소리"],
  ["softer", "음량 내리기", "minus", "소리"],
  ["play", "재생·정지", "play", "소리"],
  ["next", "다음 곡", "next", "소리"],
  ["left", "창 왼쪽 절반", "half_left", "창"],
  ["right", "창 오른쪽 절반", "half_right", "창"],
  ["full", "창 가득 채우기", "full", "창"],
  ["center", "창 가운데", "center", "창"],
  ["back", "창 되돌리기", "undo", "창"],
  ["over", "Slide Over 열기", "beside", "창"],
  ["over_add", "Slide Over로", "layouts", "창"],
  ["memo", "새 메모", "notes", "도구"],
  ["timer_5", "타이머 5분", "timer", "도구"],
  ["timer_10", "타이머 10분", "timer", "도구"],
  ["timer_25", "타이머 25분", "timer", "도구"],
  ["palette", "검색", "search", "도구"],
  ["spotlight", typeof navigator === "undefined" || navigator.userAgent.includes("Mac") ? "Spotlight" : "Windows 검색", "search", "도구"],
  ["panel", "옆 패널 열기", "beside", "도구"],
  ["drop", "파일 변환", "drop", "도구"],
  ["dial", "다이얼", "ring", "도구"],
];

export interface Deed { id: string; name: string; group: string; pic?: Pic; app?: string }
export interface Own { apps: readonly { id: string; name: string; running: boolean }[]; workflows: readonly { id: string; name: string }[]; projects: readonly { id: string; name: string }[] }

export const NOTHING: Deed = { id: "none", name: "사용 안 함", group: "", pic: "minus" };
const FIXED: Deed[] = DEEDS.map(([id, name, pic, group]) => ({ id, name, pic, group }));

function every(own: Own): Deed[] {
  return [
    ...FIXED,
    ...own.workflows.map((w): Deed => ({ id: `workflow:${w.id}`, name: w.name, pic: "ring", group: "자동 실행" })),
    ...own.projects.map((p): Deed => ({ id: `project:${p.id}`, name: p.name, pic: "layouts", group: "프로젝트" })),
    ...own.apps.map((a): Deed => ({ id: `app:${a.id}`, name: a.name, app: a.id, group: "앱" })),
  ];
}
/** The chosen one. Something that is gone by now still says what it was. */
export function deedOf(id: string, own: Own): Deed {
  if (id === "none") return NOTHING;
  const [kind, rest] = [id.split(":")[0], id.slice(id.indexOf(":") + 1)];
  const gone: Deed = kind === "app" ? { id, name: "앱", app: rest, group: "앱" } : { id, name: kind === "project" ? "프로젝트" : "자동 실행", pic: "ring", group: "" };
  return every(own).find((d) => d.id === id) ?? gone;
}
/** In groups. Of the apps only those that run, until something is searched for. */
export function found(query: string, own: Own): [string, Deed[]][] {
  const running = new Set(own.apps.filter((a) => a.running).map((a) => `app:${a.id}`));
  const all = query.trim() ? filterBy(every(own), query, (d) => `${d.name} ${d.group}`) : every(own).filter((d) => !d.app || running.has(d.id));
  const groups = new Map<string, Deed[]>();
  for (const d of all) groups.set(d.group, [...(groups.get(d.group) ?? []), d]);
  return [...groups];
}
