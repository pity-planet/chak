import { expect, it } from "vitest";
import { filterBy, score } from "./search";

it("finds by substring, ignoring case and spaces", () => {
  expect(score("logicp", "Logic Pro")).toBe(0);
  expect(score("pro", "Logic Pro")).toBe(5);
  expect(score("zzz", "Logic Pro")).toBeNull();
});
it("finds Korean names by initials and decomposed text", () => {
  expect(score("ㅅㅅㅌ", "시스템 설정")).toBe(100);
  expect(score("ㅅㅈ", "시스템 설정")).toBe(103);
  expect(score("메모", "메모".normalize("NFD"))).toBe(0);
});
it("keeps the original order when the query is empty", () => {
  expect(filterBy(["b", "a"], "", (x) => x)).toEqual(["b", "a"]);
});
