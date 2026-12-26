import { describe, expect, it } from "vitest";
import { keyCaps, toAccelerator } from "./keys";

const press = (code: string, mods: Partial<Record<"altKey" | "ctrlKey" | "metaKey" | "shiftKey", boolean>> = {}) =>
  toAccelerator({ code, altKey: false, ctrlKey: false, metaKey: false, shiftKey: false, ...mods });

describe("toAccelerator", () => {
  it("uses the physical key, so a Korean layout gives the same result", () => {
    expect(press("KeyO", { altKey: true, shiftKey: true })).toBe("Alt+Shift+O");
  });
  it("waits while only modifiers are held", () => {
    expect(press("AltLeft", { altKey: true })).toBeNull();
  });
  it("covers digits, named and function keys", () => {
    expect(press("Digit3", { ctrlKey: true })).toBe("Control+3");
    expect(press("ArrowLeft", { metaKey: true })).toBe("Super+ArrowLeft");
    expect(press("F5")).toBe("F5");
  });
});

it("shows the symbols of the current system", () => {
  expect(keyCaps("Alt+Shift+O", "macOS")).toEqual(["⌥", "⇧", "O"]);
  expect(keyCaps("Alt+Shift+O", "Windows")).toEqual(["Alt", "Shift", "O"]);
});
