import { expect, it } from "vitest";
import { folderName, picOf, way, when } from "./places";

it("says folders the way the Finder does", () => {
  expect(way("Documents/일/2025")).toBe("문서 / 일 / 2025");
  expect(way("Documents/a/b/c/d")).toBe("문서 / … / c / d");
  expect(way("/opt/x")).toBe("/opt / x");
  expect(way("홈")).toBe("홈");
  expect(folderName("작업")).toBe("작업");
});
it("knows files by their ending", () => {
  expect([picOf("a.HWP", false), picOf("a.png", false), picOf("a.png", true), picOf("이름", false)]).toEqual(["notes", "crop", "stack", "notes"]);
});
it("says dates briefly", () => {
  const now = new Date(2026, 11, 28, 1).getTime(), at = (y: number, m: number, d: number) => new Date(y, m - 1, d, 23).getTime() / 1000;
  expect([when(at(2026, 12, 28), now), when(at(2026, 12, 27), now), when(at(2026, 3, 2), now), when(at(2024, 3, 2), now), when(null)]).toEqual(["오늘", "어제", "3월 2일", "2024. 3. 2.", ""]);
});
