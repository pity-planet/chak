import { expect, it } from "vitest";
import { manual, availableSteps, add, bytes, curve, EMPTY, LENGTH, tidy, type Past, inWindow } from "./tiles";

it("keeps lines only between tiles that are there", () => {
  expect(tidy(["line", "clock", "line", "photo", "line", "dock", "line"], (t) => t !== "photo")).toEqual([{ t: "clock", at: 1 }, { t: "line", at: 2 }, { t: "dock", at: 5 }]);
  expect(tidy(["line", "line"], () => true)).toEqual([]);
});
it("remembers a fixed stretch and draws it from left to right", () => {
  let p: Past = EMPTY;
  for (let i = 0; i < LENGTH + 5; i++) p = add(p, { cpu: i / 100, memoryUsed: 1, memoryTotal: 4, down: i, up: 0, heat: 0, apps: [] });
  expect([p.cpu.length, p.cpu.at(-1), p.memory[0]]).toEqual([LENGTH, 0.34, 0.25]);
  expect(curve([0, 1], 100, 20, 1)).toBe("M0.0 20.0C50.0 20.0 50.0 0.0 100.0 0.0");
  expect(curve([5], 100, 20, 1)).toBe("");
});
it("says sizes briefly", () => { expect([bytes(961), bytes(50_000), bytes(1_700_000), bytes(2.2e7), bytes(1.7e9)]).toEqual(["961 B", "50 KB", "1.7 MB", "22 MB", "1.7 GB"]); });

it("finds a tile in the window, whichever way the engine measures inside a scaled Dock", () => {
  const there = { x: 960, y: 6, w: 90, h: 36 };
  expect(inWindow({ left: 1280, top: 8, width: 120, height: 48 }, 120, 0.75)).toEqual(there);
  expect(inWindow({ left: 960, top: 6, width: 90, height: 36 }, 120, 0.75)).toEqual(there);
  expect(inWindow({ left: 960, top: 6, width: 90, height: 36 }, 90, 1)).toEqual(there);
});

it("only offers workflows explicitly started by hand", () => {
  expect(manual({ workflow: { trigger: { kind: "manual" } } })).toBe(true);
  expect(manual({ workflow: { trigger: { kind: "timer_done" } } })).toBe(false);
  expect(manual({ workflow: { trigger: { kind: "hotkey", keys: "A" } } })).toBe(false);
});

it("opens available project references and respects snapshot support", () => {
  const steps = (["open", "missing", "ready", "needs_mapping"] as const)
    .map((state, index) => ({ state, index, kind: "file" as const, label: String(index) }));
  const refs = [{}, {}, {snapshotApp: "editor"}, {}];
  expect(availableSteps(steps, refs, false)).toEqual([0, 2]);
  expect(availableSteps(steps, refs, true)).toEqual([0]);
});
