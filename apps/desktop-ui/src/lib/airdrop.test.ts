import { expect, test } from "vitest";
import { airActions, airScore, airSearch, airSwitch } from "./airdrop";

test("visibility, transitions and rollback of the palette switch", () => {
  for (const state of ["standby", "off", "on"] as const) {
    expect(airSwitch(state, null)).toMatchObject({ checked: state === "on", busy: false });
  }
  expect(airSwitch("standby", true)).toEqual(airSwitch("starting", null));
  expect(airSwitch("on", false)).toEqual(airSwitch("ending", null));
  expect(airSwitch("starting", null)).toMatchObject({ checked: true, busy: true });
  expect(airSwitch("ending", null)).toMatchObject({ checked: false, busy: true });
});

test("only the available AirDrop action appears", () => {
  for (const state of [null, { ready: false, air: "off" }, { ready: true, air: "standby" }, { ready: true, air: "on" }] as const) {
    const label = state?.air === "on" ? "에어드롭 끄기" : "에어드롭 켜기";
    const actions = airActions(state);
    expect(actions.map(a => a.label)).toEqual([label]);
    for (const query of ["에어드롭", "AirDrop", "에어드랍", label]) expect(airScore(query, label)).not.toBeNull();
  }
  for (const air of ["starting", "ending"] as const) expect(airActions({ ready: true, air })).toEqual([]);
  expect(airActions({ ready: false, air: "off" })[0]?.detail).toContain("준비");
});

test("look for thirty seconds once the radio is on", () => {
  expect(airSearch({ ready: false, air: "off" }, true, 0)).toBe("setup");
  for (const air of ["off", "standby"] as const) {
    expect(airSearch({ ready: true, air }, true, 0)).toBe("start");
  }
  expect(airSearch({ ready: true, air: "starting" }, false, 31000)).toBe("wait");
  expect(airSearch({ ready: true, air: "on" }, false, 29999)).toBe("look");
  expect(airSearch({ ready: true, air: "on" }, false, 30000)).toBe("done");
  expect(airSearch({ ready: true, air: "off" }, false, 0)).toBe("failed");
});
