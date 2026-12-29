import { expect, test } from "vitest";
import { airActions, airScore, airSwitch } from "./airdrop";

test("visibility, transitions and rollback of the palette switch", () => {
  for (const state of ["standby", "off", "on"] as const) {
    expect(airSwitch(state, null)).toMatchObject({ checked: state === "on", busy: false });
  }
  expect(airSwitch("standby", true)).toEqual(airSwitch("starting", null));
  expect(airSwitch("on", false)).toEqual(airSwitch("ending", null));
  expect(airSwitch("starting", null)).toMatchObject({ checked: true, busy: true });
  expect(airSwitch("ending", null)).toMatchObject({ checked: false, busy: true });
});

test("both commands before setup, before a reply and while visible", () => {
  for (const state of [null, { ready: false, air: "off" }, { ready: true, air: "on" }] as const) {
    const found = (q: string) => airActions(state).filter((a) => airScore(q, a.label) !== null).map((a) => a.label);
    for (const q of ["에어드롭", "AirDrop", "에어드랍"]) expect(found(q)).toEqual(["에어드롭 켜기", "에어드롭 끄기"]);
    expect(found("에어드롭 켜기")).toEqual(["에어드롭 켜기"]);
  }
  expect(airActions({ ready: true, air: "on" })[0]?.detail).toContain("이미");
  expect(airActions({ ready: true, air: "standby" })[1]?.detail).toContain("이미");
  expect(airActions({ ready: false, air: "off" })[0]?.detail).toContain("준비");
});
