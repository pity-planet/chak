import { describe, expect, it } from "vitest";
import type { Facts } from "../look/cards";
import { coming, dayList } from "./day";
import { dayOf } from "./dates";

// A Saturday morning, by the clock of whoever runs this.
const NOW = new Date(2026, 11, 26, 9, 0, 0);
const at = (h: number, m = 0, days = 0) => new Date(2026, 11, 26 + days, h, m).getTime() / 1000;
const day = (days = 0) => dayOf(new Date(2026, 11, 26 + days));
const event = (title: string, start: number | null, end: number | null, days = 0) => ({ uid: title, title, location: null, startUnix: start, endUnix: end, allDay: start === null, day: day(days), own: true });
const facts = (change: Record<string, unknown>, events: unknown[] = []) => ({ now: NOW, today: { schedule: { calendars: [], links: [], events, unreadable: [] } }, checks: [], reminders: [], alarms: [], alarm: null, timer: null, timerSeconds: 0, ...change }) as unknown as Facts;
const alarm = (id: string, time: string, change = {}) => ({ id, time, label: id, weekdays: Array<boolean>(7).fill(false), on: true, updatedAt: "", ...change });
const check = (title: string, due?: string, done = false) => ({ id: title, title, done, updatedAt: "", ...(due ? { due } : {}) });
const names = (f: Facts) => dayList(f).map((e) => e.title);

describe("the day in one list", () => {
  it("goes by time over all kinds, and what has no hour comes last", () => {
    const f = facts({
      timer: { phase: "running", plan: { kind: "countdown", seconds: 3600 }, resting: false }, timerSeconds: 3600,
      alarms: [alarm("약", "11:30"), alarm("일찍", "08:00"), alarm("꺼짐", "12:00", { on: false }), alarm("일요일", "12:00", { weekdays: [false, false, false, false, false, false, true] })],
      reminders: [{ id: "r", title: "전화", day: day(), time: "10:30" }], checks: [check("우유")],
    }, [event("점심", at(12), at(13)), event("지난 회의", at(7), at(8)), event("회의", at(8, 30), at(9, 30)), event("휴일", null, null)]);
    expect(names(f)).toEqual(["휴일", "회의", "타이머", "전화", "약", "점심", "우유"]);
    const list = dayList(f);
    expect(list[1]).toMatchObject({ time: "08:30", note: "09:30까지" });
    expect(list[4]).toMatchObject({ time: "11:30", note: "2시간 30분 뒤" });
    expect(coming(list, at(9))?.title).toBe("전화");
  });
  it("puts what is overdue first among the tasks and what is due later last", () => {
    const f = facts({ checks: [check("나중", day(5)), check("언제든"), check("어제", day(-1)), check("끝난 일", day(), true), check("오늘 일", day())], reminders: [{ id: "x", title: "다음 주", day: day(7), time: null }, { id: "y", title: "늦은 전화", day: day(), time: "08:00" }] });
    expect(names(f)).toEqual(["어제", "오늘 일", "늦은 전화", "언제든", "나중"]);
    expect(dayList(f).filter((e) => e.late).map((e) => e.title)).toEqual(["어제", "늦은 전화"]);
  });
  it("looks at the next planned day only when this one is over", () => {
    const tomorrow = [event("아침 회의", at(9, 0, 1), at(10, 0, 1), 1), event("그다음", at(9, 0, 2), at(10, 0, 2), 2)];
    expect(names(facts({}, tomorrow))).toEqual(["아침 회의"]);
    expect(names(facts({}, [event("오늘 회의", at(15), at(16)), ...tomorrow]))).toEqual(["오늘 회의"]);
  });
  it("shows an alarm that was put off once, at its new time", () => {
    const next = { id: "약", at: at(9, 5), label: "약" };
    expect(names(facts({ alarm: { ringing: null, next } }))).toEqual(["약"]);
    // The one that is on the list already is not said twice.
    expect(names(facts({ alarms: [alarm("약", "11:30")], alarm: { ringing: null, next: { ...next, at: at(11, 30) } } }))).toEqual(["약"]);
    expect(names(facts({ alarm: { ringing: null, next: { ...next, at: at(7, 0, 1) } } }))).toEqual([]);
  });
  it("has nothing to say on an empty day", () => {
    expect(dayList(facts({}))).toEqual([]);
    expect(coming([], at(9))).toBeNull();
  });
});
