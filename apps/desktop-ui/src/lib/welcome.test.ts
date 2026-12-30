import { expect, it } from "vitest";
import { usageRows } from "./usageRows";
import greeting from "../Greeting.svelte?raw";
import welcome from "../Welcome.svelte?raw";
import palette from "../Palette.svelte?raw";
import slide from "../Slide.svelte?raw";

it("keeps the greeting in a separate page and the tour non-modal", () => {
  expect(greeting).toContain("<h1>안녕하세요</h1>");
  expect(greeting).toContain("Pretendard Variable");
  expect(greeting).toContain("prefers-reduced-motion");
  expect(greeting).not.toContain("<path");
  expect(welcome).toContain("dialog.show()");
  expect(welcome).toContain('e.key === "Escape"');
  expect(welcome).toContain("greeting(false)");
});

it("uses the open-window Pix for search and the tour", () => {
  const icon = '<Pix name="beside" size={13} />';
  expect(slide).toContain(icon);
  expect(palette).toContain('title="Slide Over로 열기">' + icon);
  expect(welcome).toContain(icon);
});

it("keeps both Claude limits in order, including real zero and missing reports", () => {
  const five = { name: "5시간", used: 0 }, week = { name: "주간", used: 17 };
  for (const values of [[five, week], [null, week], [five, null], [null, null], [week], []]) {
    const rows = usageRows(true, values);
    expect(rows.map(r => r.name)).toEqual(["5시간", "주간"]);
    expect(rows.map(r => r.value?.used)).toEqual([values.includes(five) ? 0 : undefined, values.includes(week) ? 17 : undefined]);
  }
  expect(usageRows(false, [null, week])).toEqual([{ name: week.name, value: week }]);
});
