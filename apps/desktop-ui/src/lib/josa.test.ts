import { expect, test } from "vitest";
import { josa } from "./josa";
test("the particle follows the sound", () => {
  expect(josa("계산기", "을")).toBe("계산기를");
  expect(josa("사전", "을")).toBe("사전을");
  expect(josa("“아침 준비”", "이")).toBe("“아침 준비”가");
  expect(josa("Finder", "을")).toBe("Finder을");
  expect(josa("Safari", "을")).toBe("Safari를");
  expect(josa("보고서 3", "은")).toBe("보고서 3은");
  expect(josa("", "을")).toBe("를");
});
