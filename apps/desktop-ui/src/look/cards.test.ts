import { expect, it } from "vitest";
import { ROW, row, type CardId } from "./cards";

const saved = (ids: string[], size?: "1x1" | "2x1") => ids.map((id) => ({ id, ...(size ? { size } : {}) }));
it("shows every sign until something was chosen", () => {
  expect(row(null)).toEqual([...ROW]);
  expect(new Set(ROW).size).toBe(ROW.length);
});
it("keeps the chosen order, and an empty row stays empty", () => {
  expect(row(saved(["timer", "notes"], "1x1"))).toEqual(["timer", "notes"]);
  expect(row([])).toEqual([]);
});
it("takes from the grid of earlier versions only what was hidden", () => {
  const grid = [...saved(["clock", "wind", "guard"], "1x1"), ...saved(["schedule"], "2x1"), ...saved(["notes"], "1x1")];
  expect(row(grid)).toEqual(ROW.filter((id) => ["clock", "schedule", "notes"].includes(id)));
  expect(row([{ id: "schedule", wide: true }, { id: "checks" }])).toEqual([...ROW]);
});
it("leaves out what no longer has a sign", () => {
  expect(row(saved(["guard", "calc"], "1x1"))).toEqual<CardId[]>(["calc"]);
});
