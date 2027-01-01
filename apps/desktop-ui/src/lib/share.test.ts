import { expect, it } from "vitest";
import { canDrive, type SharePeer, type ShareState } from "./api";

const peer: SharePeer = {
  id: "pc", name: "PC", system: "Windows", linked: true, clipboard: false, ask: true, hands: false,
};
const state: ShareState = { running: true, name: "", peers: [peer], inbox: "", now: null };

it("offers manual control for a linked legacy Windows peer only", () => {
  expect(canDrive(state, peer)).toBe(true);
  expect(canDrive(state, { ...peer, linked: false })).toBe(false);
  expect(canDrive(state, { ...peer, system: "macOS" })).toBe(false);
});

it("uses both advertised input capabilities independently of local permission", () => {
  const desk = { screens: [], pointer: true, keyboard: true, clipboard: false, files: false };
  const current = { ...state, board: { pc: { known: true, desk, x: 0, y: 0 } } };
  expect(canDrive(current, peer)).toBe(true);
  desk.pointer = false;
  expect(canDrive(current, peer)).toBe(false);
  desk.pointer = true;
  desk.keyboard = false;
  expect(canDrive(current, peer)).toBe(false);
});
