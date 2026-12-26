import { expect, test } from "vitest";
import { KEYS, press, START, type Sum } from "./sum";
const run = (keys: string, from: Sum = START) => keys.split(" ").reduce(press, from);
test("the sums people do in between", () => {
  expect(run("9 6 ÷ 4 =").shown).toBe("24");
  expect(run("9 6 ÷ 4 =").line).toBe("96 ÷ 4");
  expect(run("0 . 1 + 0 . 2 =").shown).toBe("0.3");
  expect(run("1 2 3 4 5 6 7").shown).toBe("1,234,567");
  expect(run("2 + 3 × 4 =").shown).toBe("20");
  expect(run("5 − 8 =").shown).toBe("-3");
});
test("equals again repeats, a second sign changes one's mind", () => {
  expect(run("2 × 3 = = =").shown).toBe("54");
  expect(run("8 + × 2 =").shown).toBe("16");
  expect(run("8 + 1 = 5").shown).toBe("5");
});
test("percent as people mean it", () => {
  expect(run("2 0 0 + 1 0 % =").shown).toBe("220");
  expect(run("5 0 %").shown).toBe("0.5");
});
test("nothing breaks it", () => {
  expect(run("5 ÷ 0 =").shown).toBe("오류");
  expect(run("5 ÷ 0 = 7").shown).toBe("7");
  expect(run("5 ÷ 0 = +").shown).toBe("0");
  expect(run("1 . . 5 ⌫ ⌫ ⌫ ⌫").shown).toBe("0");
  expect(run("1 2 ± ± ±").shown).toBe("-12");
  expect(run(Array(30).fill("9").join(" ")).shown.replace(/\D/g, "").length).toBe(12);
  let s = START;
  for (let i = 0; i < 4000; i++) { s = press(s, KEYS[(i * 7919 + (i >> 3)) % KEYS.length]![0]); expect(s.shown.length).toBeLessThan(22); }
});
