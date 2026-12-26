import { expect, test } from "vitest";
import { deedOf, found, type Own } from "./corners";

const own: Own = {
  apps: [{ id: "com.apple.Safari", name: "Safari", running: true }, { id: "com.apple.Maps", name: "지도", running: false }],
  workflows: [{ id: "w1", name: "아침 준비" }],
  projects: [{ id: "p1", name: "보고서" }],
};
test("everything stands in its group, apps that do not run only when searched for", () => {
  const all = found("", own);
  expect(all.map(([g]) => g)).toEqual(["화면", "소리", "창", "도구", "자동 실행", "프로젝트", "앱"]);
  expect(all.at(-1)?.[1].map((d) => d.name)).toEqual(["Safari"]);
  expect(found("ㅈㄷ", own).flatMap(([, d]) => d.map((x) => x.id))).toContain("app:com.apple.Maps");
  expect(found("타이머", own)[0]?.[1]).toHaveLength(3);
  expect(found("없는 것", own)).toEqual([]);
});
test("a choice has a name even when it is gone", () => {
  expect(deedOf("workflow:w1", own).name).toBe("아침 준비");
  expect(deedOf("project:x", own).name).toBe("프로젝트");
  expect(deedOf("app:com.x", own).app).toBe("com.x");
  expect(deedOf("none", own).name).toBe("사용 안 함");
});
