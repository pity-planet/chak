import { expect, test } from "vitest";
import { cityOf, isZone, KNOWN, OTHERS } from "./cities";
test("every city is a time zone the system can use", () => {
  for (const z of KNOWN) expect(() => new Intl.DateTimeFormat("ko-KR", { timeZone: z }), z).not.toThrow();
});
test("a zone goes by its name here, or by its own", () => {
  expect([cityOf("America/New_York"), cityOf("America/Argentina/Buenos_Aires")]).toEqual(["뉴욕", "Buenos Aires"]);
  expect(OTHERS).not.toContain("Asia/Seoul");
  expect([isZone("Asia/Seoul"), isZone(""), isZone("Mars/Olympus")]).toEqual([true, false, false]);
});
