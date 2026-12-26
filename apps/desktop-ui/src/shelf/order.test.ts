import { expect, it } from "vitest";
import type { ShelfItem } from "../lib/api";
import { keyOf, laid, landing, moved, movedAmong, ordered, reach, remembered, room } from "./order";

const item = (kind: ShelfItem["kind"], name: string, appId: string | null = null): ShelfItem => ({ kind, name, appId, running: false, badge: null });
const DOCK = [item("app", "가", "a"), item("app", "나", "b"), item("app", "다", "c"), item("line", ""), item("place", "자료"), item("place", "사진"), item("window", "문서"), item("trash", "휴지통")];
const names = (l: { it: ShelfItem }[]) => l.map(({ it }) => it.name || "|").join(" ");

it("lays things out in rows as the page does", () => {
  expect(laid([50, 60, 40], 6, Infinity, 58)).toEqual([{ x: 0, y: 0 }, { x: 56, y: 0 }, { x: 122, y: 0 }]);
  expect(laid([50, 60, 40], 6, 116, 58)).toEqual([{ x: 0, y: 0 }, { x: 56, y: 0 }, { x: 0, y: 58 }]);
});
it("lands where it is nearest, along the row and in the row below", () => {
  const at = (x: number, y = 0, wide = Infinity) => landing([50, 50, 50], 50, 6, wide, 58, { x, y });
  expect([at(-300), at(27), at(29), at(115), at(900)]).toEqual([0, 0, 1, 2, 3]);
  expect([at(0, 50, 106), at(60, 50, 106), at(60, 5, 106)]).toEqual([2, 3, 1]);
  expect(landing([50, 50, 50], 50, 6, Infinity, 58, { x: 900, y: 0 }, 1, 2)).toBe(2);
});
it("makes room exactly as wide as what comes, and closes the gap it leaves", () => {
  const xs = (from: number, to: number | null, own: number) => room([50, 100, 30], from, to, own, 6, Infinity, 58).map((s) => s.x);
  expect(xs(0, 2, 50)).toEqual([0, -56, -56]);
  expect(xs(2, 0, 30)).toEqual([36, 36, 0]);
  expect(xs(1, 1, 100)).toEqual([0, 0, 0]);
  expect(xs(0, null, 50)).toEqual([0, -56, -56]);
  expect(xs(-1, 1, 20)).toEqual([0, 26, 26]);
  expect(xs(-1, null, 20)).toEqual([0, 0, 0]);
});
it("moves what is seen and keeps what waits unseen", () => {
  expect(moved(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
  const all = ["clock", "photo", "line", "weather", "dock"], seen = [0, 2, 4];
  expect(movedAmong(all, seen, 0, 2)).toEqual(["photo", "line", "weather", "dock", "clock"]);
  expect(movedAmong(all, seen, 2, 0)).toEqual(["dock", "clock", "photo", "line", "weather"]);
  expect(movedAmong(all, seen, 0, 1)).toEqual(["photo", "line", "clock", "weather", "dock"]);
  expect(movedAmong(all, [0], 0, 0)).toEqual(all);
});
it("puts the apps into the user's order, new ones behind, lines and trash where they were", () => {
  expect(names(ordered(DOCK, []))).toBe("가 나 다 | 자료 사진 문서 휴지통");
  const own = ordered(DOCK, ["place:사진", "app:c", "app:gone", "app:a"]);
  expect(names(own)).toBe("다 가 나 | 사진 자료 문서 휴지통");
  // It is pressed by its place in the system Dock.
  expect(own.map((p) => p.at)).toEqual([2, 0, 1, 3, 5, 4, 6, 7]);
  expect([reach(own, 1), reach(own, 4)]).toEqual([[0, 2], [4, 5]]);
  expect([keyOf(DOCK[6]!), keyOf(DOCK[7]!)]).toEqual([null, null]);
});
it("remembers the place of an app that is not there now", () => {
  expect(remembered(["a", "x", "b"], ["b", "a", "c"])).toEqual(["b", "a", "x", "c"]);
  expect(remembered(["x", "y", "a"], ["a", "a"])).toEqual(["x", "y", "a"]);
});
