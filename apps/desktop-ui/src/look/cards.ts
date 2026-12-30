import { repeats, until } from "../today/alarms";
import { dayName } from "../today/dates";
import type { AlarmItem, AlarmState, CheckItem, DayItem, HabitItem, NoteItem, PagerPage, Reminder, TimerView, TodayState, WeatherView } from "../lib/api";
import type { Hue } from "./light";
import type { Pic } from "./Pix.svelte";
import type { Shape } from "./Viz.svelte";

export type CardId = "clock" | "alarm" | "battery" | "weather" | "schedule" | "checks" | "habits" | "days" | "pomodoro" | "timer" | "usage" | "notes" | "pager" | "iphone" | "calc";
/** What a card says at a glance. `figure` is drawn in dots, so it holds figures only. */
export interface Glance { name: string; sub: string; field: Hue; pic: Pic; figure?: string; unit?: string; words?: string; foot: string; right?: string; shape?: Shape }

/** The cards of the page 오늘, in their order. */
const windows = typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
export const ROW: readonly CardId[] = ["timer", "pomodoro", "schedule", "checks", "notes", ...(windows ? ["iphone" as const] : []), "habits", "days", "alarm", "calc", "weather", "clock", "usage", "pager", "battery"];
export const NAMES: Record<CardId, string> = { iphone: "아이폰", clock: "시계", alarm: "알람", battery: "배터리", weather: "날씨", schedule: "일정", checks: "할 일", habits: "습관", days: "D-day", timer: "타이머", pomodoro: "뽀모도로", usage: "사용 시간", notes: "메모", pager: "알림", calc: "계산기" };

export interface Facts {
  now: Date;
  today: TodayState;
  weather: WeatherView | null;
  checks: CheckItem[];
  /** Those of the Mac that are not done, when they are connected. */
  reminders: Reminder[];
  habits: HabitItem[];
  days: DayItem[];
  notes: NoteItem[];
  pages: PagerPage[];
  timer: TimerView | null;
  alarms: AlarmItem[];
  alarm: AlarmState | null;
  /** Seconds left or run, already counted on since the last word from the host. */
  timerSeconds: number;
  /** The last result of the calculator. */
  sum?: string;
}

const two = (n: number) => String(n).padStart(2, "0");
export const clock = (d: Date) => `${two(d.getHours())}:${two(d.getMinutes())}`;
export const span = (sec: number) => (sec < 60 ? `${Math.floor(sec)}초` : sec < 3600 ? `${Math.floor(sec / 60)}분` : `${Math.floor(sec / 3600)}시간 ${Math.floor(sec / 60) % 60}분`);
export const run = (s: number) => (s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${two(Math.floor(s / 60))}:${two(s % 60)}`);
const share = (hm: string | null) => { const m = /^(\d\d):(\d\d)$/.exec(hm ?? ""); return m ? (Number(m[1]) * 60 + Number(m[2])) / 1440 : null; };
/** How far the sun is on its way, 0 at sunrise and 1 at sunset. */
export function sun(now: Date, rise: string | null, set: string | null): number | null {
  const [a, b] = [share(rise), share(set)];
  if (a === null || b === null || b <= a) return null;
  return ((now.getHours() * 60 + now.getMinutes()) / 1440 - a) / (b - a);
}
const POINTS = ["북", "북동", "동", "남동", "남", "남서", "서", "북서"];
export const compass = (deg: number) => POINTS[Math.round(deg / 45) % 8] ?? "";
export const dayShare = (now: Date, unix: number) => { const m = new Date(now); m.setHours(0, 0, 0, 0); return (unix * 1000 - m.getTime()) / 86_400_000; };

export function nextEvent(f: Facts) {
  return f.today.schedule.events.find((e) => !e.allDay && (e.startUnix ?? 0) * 1000 > f.now.getTime()) ?? null;
}

export function glance(id: CardId, f: Facts): Glance {
  const { now, today: t } = f;
  const base = (field: Hue, pic: Pic, sub: string) => ({ name: NAMES[id], sub, field, pic });
  switch (id) {
    case "clock":
      return { ...base("ink", "clock", now.toLocaleDateString("ko-KR", { month: "long", day: "numeric" })), figure: clock(now), foot: now.toLocaleDateString("ko-KR", { weekday: "long" }), shape: { kind: "scale", at: (now.getHours() * 60 + now.getMinutes()) / 1440 } };
    case "alarm": {
      const ringing = f.alarm?.ringing, next = f.alarm?.next, a = f.alarms.find((x) => x.id === (ringing ?? next)?.id);
      if (ringing) return { ...base("coral", "alarm", "울리는 중"), figure: ringing.time, foot: ringing.label, shape: { kind: "ring", at: 1 } };
      if (!next) return { ...base("coral", "alarm", f.alarms.length ? "모두 꺼짐" : "알람 없음"), words: "알람 추가", foot: "" };
      const at = new Date(next.at * 1000);
      return { ...base("coral", "alarm", until(next.at, now.getTime() / 1000)), figure: clock(at), foot: next.label || (a ? (a.date ? dayName(a.date) : repeats(a.weekdays)) : ""), right: `켜짐 ${f.alarms.filter((x) => x.on).length}`, shape: { kind: "scale", at: (at.getHours() * 60 + at.getMinutes()) / 1440 } };
    }
    case "battery":
      if (!t.battery) return { ...base("lime", "battery", "전원 연결"), words: "배터리 없음", foot: "" };
      return { ...base("lime", "battery", t.battery.charging ? "충전 중" : t.battery.plugged ? "전원 연결" : "배터리 사용 중"), figure: String(t.battery.percent), unit: "%", foot: t.battery.minutesLeft ? `${span(t.battery.minutesLeft * 60)} 남음` : "", shape: { kind: "slider", at: t.battery.percent / 100 } };
    case "weather": {
      const w = f.weather?.weather;
      if (!w) return { ...base("sky", "weather", "꺼짐"), words: "도시 선택", foot: "" };
      const at = sun(now, w.sunrise, w.sunset);
      return { ...base("sky", "weather", w.place), figure: `${Math.round(w.temperature)}°`, foot: w.sky, right: w.high !== null && w.low !== null ? `${Math.round(w.high)}° / ${Math.round(w.low)}°` : "", ...(at !== null ? { shape: { kind: "arc", at } } : {}) };
    }
    case "schedule": {
      const next = nextEvent(f);
      const count = t.schedule.events.filter((e) => e.day === today(now)).length;
      const marks = t.schedule.events.filter((e) => !e.allDay && e.startUnix !== null).map((e) => dayShare(now, e.startUnix ?? 0)).filter((x) => x >= 0 && x <= 1);
      return { ...base("rose", "schedule", next ? next.title : count ? "남은 일정 없음" : "오늘 일정 없음"), ...(next ? { figure: clock(new Date((next.startUnix ?? 0) * 1000)) } : { figure: String(count) }), foot: next ? (next.day === today(now) ? until(next.startUnix ?? 0, now.getTime() / 1000) : dayName(next.day)) : "", right: `오늘 ${count}개`, shape: { kind: "marks", at: marks, now: dayShare(now, now.getTime() / 1000) } };
    }
    case "checks": {
      const left = f.checks.filter((c) => !c.done).length + f.reminders.length;
      return { ...base("teal", "checks", left ? "남은 할 일" : f.checks.length ? "모두 완료" : "할 일 없음"), figure: String(left), foot: f.checks.find((c) => !c.done)?.title ?? f.reminders[0]?.title ?? "", shape: { kind: "beads", on: f.checks.slice(0, 10).map((c) => c.done) } };
    }
    case "habits": {
      const due = f.habits.filter((h) => h.week[(now.getDay() + 6) % 7] !== null);
      const done = due.filter((h) => h.doneToday).length;
      return { ...base("dusk", "habits", "이번 주"), figure: String(done), unit: `/${due.length}`, foot: f.habits.length ? (f.habits[0]?.title ?? "") : "", ...(f.habits.length ? { shape: { kind: "matrix", rows: f.habits.slice(0, 3).map((h) => h.week) } } : {}) };
    }
    case "days": {
      const d = [...f.days].filter((x) => x.left !== undefined && x.left >= 0).sort((a, b) => (a.left ?? 0) - (b.left ?? 0))[0];
      if (!d) return { ...base("lilac", "days", "D-day 없음"), words: "날짜 추가", foot: "" };
      return { ...base("lilac", "days", d.title), figure: d.left === 0 ? "D-0" : `D-${d.left}`, foot: d.next ? new Date(`${d.next}T00:00`).toLocaleDateString("ko-KR", { month: "long", day: "numeric" }) : "", shape: { kind: "wave", at: 1 - Math.min(100, d.left ?? 0) / 100 } };
    }
    case "pomodoro": return { ...base("lime", "timer", "집중"), figure: "25:00", foot: "", shape: { kind: "ring", at: 1 } };
    case "timer": {
      const v = f.timer;
      if (!v || v.phase === "idle") return { ...base("ember", "timer", "시작 전"), figure: "00:00", foot: "", shape: { kind: "scale", at: 0 } };
      const total = v.plan?.kind === "countdown" || v.plan?.kind === "break" ? v.plan.seconds : 0;
      return { ...base(v.resting ? "lime" : "ember", "timer", v.phase === "paused" ? "일시 정지" : v.phase === "complete" ? "완료" : v.plan?.kind === "break" ? "쉬는 시간" : v.plan?.kind === "stopwatch" ? "스톱워치" : "진행 중"), figure: run(f.timerSeconds), foot: total ? `전체 ${span(total)}` : "", shape: { kind: "scale", at: total ? 1 - f.timerSeconds / total : (f.timerSeconds % 60) / 60 } };
    }
    case "usage":
      if (!t.usage) return { ...base("violet", "usage", "꺼짐"), words: "사용 시간 기록 켜기", foot: "" };
      return { ...base("violet", "usage", "오늘"), figure: `${Math.floor(t.usage.total / 3600)}:${two(Math.floor(t.usage.total / 60) % 60)}`, foot: t.usage.apps[0]?.name ?? "", right: `최장 휴식 ${span(t.usage.longestBreak)}`, shape: { kind: "bars", values: t.usage.hours, now: now.getHours() } };
    case "iphone":
      return { ...base("sky", "phone", ""), words: "아이폰", foot: "" };
    case "notes":
      return { ...base("sun", "notes", `${f.notes.length}개`), words: f.notes[0]?.text.trim() || "메모 추가", foot: f.notes[0] ? new Date(f.notes[0].updatedAt).toLocaleDateString("ko-KR", { month: "long", day: "numeric" }) : "" };
    case "pager":
      return { ...base("black", "pager", f.pages.length ? `${f.pages.length}개` : "알림 없음"), words: f.pages[0]?.text ?? "", foot: f.pages[0]?.source ?? "" };
    case "calc":
      if (f.sum) return { ...base("sky", "calc", "마지막 답"), ...(/^-?[\d.]{1,7}$/.test(f.sum) ? { figure: f.sum } : { words: f.sum }), foot: "" };
      return { ...base("sky", "calc", "단위 변환"), words: "계산하기", foot: "" };
  }
}
/** A card in one line, for those who hear it. */
export const say = (g: Glance) => [g.name, g.sub, g.figure ? `${g.figure}${g.unit ?? ""}` : g.words, g.foot, g.right].filter(Boolean).join(", ");
function today(d: Date) { return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`; }
/** Those that were chosen. Earlier versions had a grid of cards with sizes: of it only what was hidden still counts, and
    the very first one always kept them all. */
export function row(saved: TodayState["layout"]): CardId[] {
  if (!saved || (saved.length && saved.every((w) => w.size === undefined))) return [...ROW];
  const ids = saved.map((w) => w.id).filter((id): id is CardId => ROW.some((r) => r === id));
  return saved.some((w) => w.size !== "1x1") ? ROW.filter((id) => ids.includes(id)) : ids;
}
