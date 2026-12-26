import { expect, test } from "vitest";
import { dayAfter } from "./dates";
import { long, oclock, words } from "./words";

test("times and lengths as they are said", () => {
  expect(["00:05", "07:30", "12:00", "15:00", "23:59"].map(oclock)).toEqual(["오전 12:05", "오전 7:30", "오후 12:00", "오후 3:00", "오후 11:59"]);
  expect([45, 210, 600, 3600, 5400].map(long)).toEqual(["45초", "3분 30초", "10분", "1시간", "1시간 30분"]);
});
test("where it goes is said", () => {
  const here = { calendar: false, reminders: false }, mac = { calendar: true, reminders: true };
  const event = { kind: "event", title: "회의", day: dayAfter(1), start: "15:00", end: null } as const, check = { kind: "check", title: "우유 사기", due: dayAfter(0) } as const;
  expect([words(event, here).what, words(event, mac).what, words(event, here).when]).toEqual(["일정", "맥 캘린더", "내일 오후 3:00"]);
  expect([words(check, here).what, words(check, mac).what, words(check, here).when]).toEqual(["할 일", "미리 알림", "오늘까지"]);
});
