/** The day as one list, in the order of time: what runs, what is planned, what rings, and then what has no hour. */
import type { AlarmItem, CheckItem, Reminder } from "../lib/api";
import { clock, type Facts } from "../look/cards";
import { until } from "./alarms";
import { dayName, dayOf } from "./dates";

export interface Entry {
  key: string;
  kind: "timer" | "event" | "alarm" | "task";
  /** When it begins or rings; null for what has no hour. */
  at: number | null;
  /** What stands before the name. */
  time: string;
  title: string;
  note: string;
  late?: boolean;
  check?: CheckItem;
  reminder?: Reminder;
}

/** The moment a clock on the wall shows this time on that day. */
const moment = (day: string, time: string) => new Date(`${day}T${time.padStart(5, "0")}:00`).getTime() / 1000;
/** Whether it rings today at all. One without days and without a date rings at the next such hour. */
const today = (a: AlarmItem, now: Date, day: string) => (a.weekdays.includes(true) ? a.weekdays[(now.getDay() + 6) % 7] === true : !a.date || a.date === day);

export function dayList(f: Facts): Entry[] {
  const { now } = f, secs = now.getTime() / 1000, day = dayOf(now), timed: Entry[] = [], whole: Entry[] = [], tasks: Entry[] = [];
  const hour = (at: number) => clock(new Date(at * 1000));

  if (f.timer && f.timer.phase !== "idle") {
    const p = f.timer.plan?.kind, over = f.timer.phase === "complete";
    const title = over ? "타이머 종료" : p === "stopwatch" ? "스톱워치" : f.timer.resting || p === "break" ? "쉬는 시간" : p === "pomodoro" ? "집중" : "타이머";
    // It stands where it ends; what stands still or has no end is about now.
    timed.push({ key: "timer", kind: "timer", at: f.timer.phase === "running" && p !== "stopwatch" ? secs + f.timerSeconds : secs, time: "", title, note: f.timer.phase === "paused" ? "일시 정지" : "" });
  }

  const events = f.today.schedule.events;
  const planned = (e: (typeof events)[number], note: string): Entry => ({ key: `${e.uid}-${e.day}-${e.startUnix ?? ""}`, kind: "event", at: e.allDay ? null : e.startUnix, time: e.allDay || e.startUnix === null ? "종일" : hour(e.startUnix), title: e.title, note });
  const comes = events.filter((e) => !e.allDay && (e.startUnix ?? 0) > secs);
  for (const e of events) {
    if (e.allDay) { if (e.day === day) whole.push(planned(e, "")); }
    else if ((e.startUnix ?? 0) <= secs) { if ((e.endUnix ?? 0) > secs) timed.push(planned(e, `${hour(e.endUnix ?? 0)}까지`)); }
    else if (e.day === day) timed.push(planned(e, until(e.startUnix ?? 0, secs)));
  }

  const rings = (id: string, at: number, title: string) => timed.push({ key: `alarm-${id}`, kind: "alarm", at, time: hour(at), title: title || "알람", note: until(at, secs) });
  for (const a of f.alarms) { const at = moment(day, a.time); if (a.on && today(a, now, day) && at > secs) rings(a.id, at, a.label); }
  // One that was put off by some minutes is not at the hour that is written down.
  const next = f.alarm?.next;
  if (next && dayOf(new Date(next.at * 1000)) === day && !timed.some((t) => t.kind === "alarm" && Math.abs((t.at ?? 0) - next.at) < 60)) rings("next", next.at, next.label);

  const due = (d: string | null) => (d && d < day ? { note: "지남", late: true } : { note: d ? (d === day ? "오늘까지" : `${dayName(d)}까지`) : "" });
  for (const c of f.checks) if (!c.done) tasks.push({ key: c.id, kind: "task", at: null, time: "", title: c.title, ...due(c.due ?? null), check: c });
  for (const r of f.reminders) {
    if (r.day && r.day > day) continue;
    const at = r.day === day && r.time ? moment(day, r.time) : null;
    (at !== null && at > secs ? timed : tasks).push({ key: r.id, kind: "task", at, time: at === null ? "" : hour(at), title: r.title, ...(at === null ? due(r.day) : at > secs ? { note: until(at, secs) } : { note: "지남", late: true }), reminder: r });
  }
  // What is due comes first, then the order they were put in; what is due later waits at the end.
  const last = (t: Entry) => t.check?.due ?? t.reminder?.day ?? null, rank = (t: Entry) => { const d = last(t); return d === null ? 1 : d <= day ? 0 : 2; };
  tasks.sort((a, b) => rank(a) - rank(b) || (last(a) ?? "").localeCompare(last(b) ?? ""));

  timed.sort((a, b) => (a.at ?? 0) - (b.at ?? 0));
  // The next day only when nothing is planned any more on this one.
  const later = comes.some((e) => e.day === day) ? [] : comes.filter((e) => e.day === comes[0]?.day).slice(0, 3).map((e) => planned(e, dayName(e.day)));
  return [...whole, ...timed, ...tasks, ...later];
}
/** The one thing that comes next, for the top of the page. */
export const coming = (list: Entry[], secs: number): Entry | null => list.find((e) => e.kind !== "timer" && e.at !== null && e.at > secs) ?? null;
