import { expect, it } from "vitest";
import { History, average, cropBox, head, hit, move, type Mark } from "./draw";

const crop = { x:10,y:20,w:100,h:60 };
const a = { x:10,y:20 }, b = { x:90,y:60 };
const pen: Mark = { kind:"pen", points:[a,b], size:2, color:"red" };

it("restores crops and marks and discards a redo branch", () => {
  const h = new History({ crop,marks:[] });
  h.push({ crop,marks:[pen] });
  h.push({ crop:cropBox(a,b,crop),marks:[pen] });
  h.undo();
  expect(h.now).toEqual({ crop,marks:[pen] });
  h.redo();
  expect(h.now.crop.w).toBe(80);
  h.undo();
  h.undo();
  expect(h.now.marks).toEqual([]);
  h.push({ crop,marks:[] });
  h.redo();
  expect(h.now.marks).toEqual([]);
});

it("clips reversed selections and keeps eight pixels at the edge", () => {
  expect(cropBox({ x:120,y:100 },{ x:-4,y:0 },crop)).toEqual(crop);
  expect(cropBox({ x:109,y:79 },{ x:111,y:82 },crop)).toEqual({ x:102,y:72,w:8,h:8 });
});

it("hits the front stroke, skips hollow interiors and moves immutably", () => {
  const rect: Mark = { ...pen,kind:"rect" };
  expect(hit([pen,rect],a)).toBe(1);
  expect(hit([pen,rect],{ x:50,y:40 })).toBe(0);
  expect(hit([move(pen,0,20)],a)).toBe(-1);
  expect(pen.points[0]).toEqual(a);
});

it("scales symmetric arrow wings and limits short arrows", () => {
  const [l,r] = head({ x:0,y:0 },{ x:80,y:0 },3);
  expect(l!.y).toBeCloseTo(-r!.y);
  expect(Math.hypot(80-l!.x,l!.y)).toBeCloseTo(12);
  expect(head(a,a,3)).toEqual([a,a]);
});

it("averages only the requested RGBA columns", () => {
  const pixels = new Uint8ClampedArray([0,0,0,255, 20,10,60,255, 0,0,0,255, 41,30,20,255]);
  expect(average(pixels,2,1,0,1,2)).toEqual([31,20,40]);
});
