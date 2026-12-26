import { expect, test } from "vitest";
import { repeats, turn, until } from "./alarms";
const w = (...on: number[]) => Array.from({ length: 7 }, (_, i) => on.includes(i));
test("weekdays in words", () => {
  expect([w(), w(0, 1, 2, 3, 4, 5, 6), w(0, 1, 2, 3, 4), w(5, 6), w(0, 2)].map(repeats)).toEqual(["한 번", "매일", "평일", "주말", "월 수"]);
});
test("how long until", () => {
  expect([0, 59, 60, 61, 3600, 5400, 86_400, 100_000].map((s) => until(s, 0))).toEqual(["곧", "1분 뒤", "1분 뒤", "2분 뒤", "1시간 뒤", "1시간 30분 뒤", "1일 뒤", "1일 3시간 뒤"]);
});
test("time turns round", () => {
  expect([turn(23, 1, 24), turn(0, -5, 60), turn(58, 5, 60)]).toEqual([0, 55, 3]);
});
