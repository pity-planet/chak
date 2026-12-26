import { expect, test } from "vitest";
import { Board, ending, shine, span } from "./board";

const run = (b: Board, seconds: number, share = 0) => { let moves = true; for (let t = 0; t < seconds; t += 1 / 30) moves = b.step(1 / 30, share); return moves; };

test("one length turns into the next dot by dot and ends as if it had always been there", () => {
  const b = new Board(), fresh = new Board();
  b.write("3:34");
  const before = b.dots.length;
  expect(b.dots.every((d) => d.now === 1)).toBe(true);
  b.write("12:05");
  b.step(1 / 30, 0);
  // At the beginning the old ones are still there and the new ones not yet.
  expect(b.dots.filter((d) => d.now === 1).length).toBeGreaterThan(before * 0.8);
  expect(run(b, 3)).toBe(false);
  fresh.write("12:05");
  const keys = (x: Board) => x.dots.map((d) => `${d.col}/${d.row}`).sort();
  expect(keys(b)).toEqual(keys(fresh));
  expect(b.columns).toBe(fresh.columns);
});
test("the seconds do not move when the minutes get a second place", () => {
  const right = (text: string) => { const b = new Board(); b.write(text); return b.dots.filter((d) => d.col < 14).map((d) => `${d.col}/${d.row}`).sort(); };
  expect(right("9:59")).toEqual(right("19:59"));
});
test("the light glides after a jump and follows without delay while the song goes on", () => {
  const b = new Board();
  b.write("3:00");
  b.step(1 / 30, 0.5);
  expect(b.front).toBeGreaterThan(0.05);
  expect(b.front).toBeLessThan(0.3);
  run(b, 1.5, 0.5);
  expect(b.front).toBe(0.5);
  b.step(1 / 30, 0.501);
  expect(b.front).toBe(0.501);
});
test("what has been played is brighter than what is to come, and the head is largest", () => {
  const [past, head, rest] = [2, 10, 18].map((x) => shine(x, 10, 0.4, 0, 0));
  expect(past!.a).toBeGreaterThan(rest!.a * 2);
  expect(head!.r).toBeGreaterThan(rest!.r);
  expect(past!.a).toBeGreaterThan(rest!.a + 0.5);
  // Dots never touch each other, however loud it is.
  expect(shine(10, 10, 1, 1, 1).r).toBeLessThan(0.66);
  // Nothing is lit before the song has begun.
  expect(shine(2, 0, 0, 0, 0).a).toBeLessThan(0.4);
});
test("only the last five seconds beat", () => {
  expect([ending(60), ending(0), ending(NaN)]).toEqual([0, 0, 0]);
  expect(ending(3.99)).toBeGreaterThan(0.9);
  expect(ending(3.2)).toBeLessThan(0.1);
});
test("time is said as people say it", () => {
  expect([span(20), span(2520), span(3600), span(4330)]).toEqual(["", "42분", "1시간", "1시간 12분"]);
});
