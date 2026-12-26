import { expect, test } from "vitest";
import { ALL, stepped } from "./jobs";
import host from "../../../desktop-host/src/slide.rs?raw";

test("a step takes an eighth of a turn, and a hard turn is still one step", () => {
  expect(stepped(0, 44)).toEqual([0, 44]);
  expect(stepped(44, 1)).toEqual([1, 0]);
  expect(stepped(-30, -400)).toEqual([-1, 0]);
  expect(stepped(30, -30)).toEqual([0, 0]);
});
test("the host knows the same ones", () => {
  const body = /pub enum DialJob \{([^}]*)\}/.exec(host)?.[1] ?? "";
  expect(body.split(",").map((w) => w.trim().toLowerCase()).filter(Boolean)).toEqual(ALL);
});
