/** What a written line will become, in the few words shown while it is written and after it was done. */
import type { TimerPlan } from "../lib/api";
import { span } from "../look/cards";
import type { Pic } from "../look/Pix.svelte";
import { repeats } from "./alarms";
import { dayName } from "./dates";
import type { Meant } from "./understand";

export interface Words { pic: Pic; /** What it becomes. */ what: string; /** When or how long. */ when: string; title: string }

/** 오후 3:00, as it is said: here a mistake between morning and evening has to be seen at once. */
export function oclock(time: string): string {
  const [h = 0, m = 0] = time.split(":").map(Number);
  return `${h < 12 ? "오전" : "오후"} ${h % 12 || 12}:${String(m).padStart(2, "0")}`;
}
export const long = (s: number) => span(s).replace(" 0분", "").replace(/^(\d+)분$/, (_, m: string) => (s % 60 ? `${m}분 ${Math.round(s % 60)}초` : `${m}분`));
function plan(p: TimerPlan): [string, string] {
  switch (p.kind) {
    case "stopwatch": return ["스톱워치", ""];
    case "pomodoro": return ["집중과 휴식", `${long(p.workSeconds)}, ${long(p.restSeconds)}`];
    case "break": return ["휴식", long(p.seconds)];
    case "countdown": return ["타이머", long(p.seconds)];
  }
}

/** `reminders` and `calendar` tell whether it goes to the lists of the Mac. */
export function words(m: Meant, goes: { calendar: boolean; reminders: boolean }): Words {
  switch (m.kind) {
    case "sum": return { pic: "calc", what: "계산", when: "", title: "" };
    case "timer": { const [what, when] = plan(m.plan); return { pic: "timer", what, when, title: "" }; }
    case "alarm": return { pic: "alarm", what: "알람", when: `${m.date ? dayName(m.date) : repeats(m.weekdays)} ${oclock(m.time)}`, title: m.label };
    case "event": return { pic: "schedule", what: goes.calendar ? "맥 캘린더" : "일정", when: `${dayName(m.day)} ${m.start ? `${oclock(m.start)}${m.end ? `–${oclock(m.end)}` : ""}` : "종일"}`, title: m.title };
    case "check": return { pic: "checks", what: goes.reminders ? "미리 알림" : "할 일", when: m.due ? `${dayName(m.due)}까지` : "", title: m.title };
    case "habit": return { pic: "habits", what: "습관", when: repeats(m.weekdays), title: m.title };
    case "day": return { pic: "days", what: "D-day", when: `${dayName(m.date)}${m.repeat === "yearly" ? ", 매년" : ""}`, title: m.title };
    case "note": return { pic: "notes", what: "메모", when: "", title: m.text };
    case "unfinished": return m.of === "alarm" ? { pic: "alarm", what: "알람", when: "몇 시에 울릴까요?", title: "" } : { pic: "timer", what: "타이머", when: "몇 분으로 할까요?", title: "" };
  }
}
