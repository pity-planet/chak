import { expect, test } from "vitest";
import { follow } from "../Quick.svelte";

test("the dial and slider follow only their own screen", () => {
  const display = { displayId: "a", level: 0.5, name: "A", reason: null };
  expect(follow(display, { displayId: "b", level: 0.8 })).toBe(display);
  expect(follow(display, { displayId: "a", level: 0.8 })?.level).toBe(0.8);
  expect(follow(display, { displayId: "a", level: null })?.level).toBeNull();
});

import { render } from "svelte/server";
import Alarms from "./Alarms.svelte";

test("the awake condition is visible without hovering", () => {
  const { body } = render(Alarms, { props: { act: async () => {} } });
  expect(body).toContain("컴퓨터가 잠자기 상태가 아닐 때만 울립니다");
  expect(body).not.toContain('class="why"');
});
