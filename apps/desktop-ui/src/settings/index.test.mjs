/** The index against the pages, the host and the list of functions: nothing in it may lead nowhere, and nothing may be missing from it. */
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { PAGE } from "../look/hues";
import { along, find, GROUPS, isPage, PAGES, pageOf, SETTINGS, TILES } from "./index";

const src = join(dirname(fileURLToPath(import.meta.url)), "..");
const host = join(src, "../../desktop-host/src");
const read = (path) => readFileSync(path, "utf8");
const app = read(join(src, "App.svelte"));
const bodies = Object.fromEntries([...app.slice(app.indexOf("BODIES"), app.indexOf("OPENS")).matchAll(/(\w+): \(\) => import\("(\.\/[^"]+)"\)/g)].map((m) => [m[1], join(src, m[2])]));
const ids = PAGES.map((p) => p.id);

describe("pages", () => {
  it("rejects Windows-only destinations on Mac even when opened directly", () => {
    for (const id of ["taskbar", "iphone"]) {
      expect(isPage(id, true)).toBe(false);
      expect(isPage(id, false)).toBe(true);
    }
    expect(isPage("menubar", true)).toBe(true);
    expect(isPage("games", true)).toBe(false);
  });
  it("keeps connections above tools on both platforms", () => {
    expect(GROUPS.map(([name]) => name)).toEqual(["", "화면", "조작", "연결", "도구", "앱"]);
  });
  it("are the same here and in the host, in the same order", () => {
    const rust = read(join(host, "commands.rs")), list = rust.slice(rust.indexOf("pub const PAGES"), rust.indexOf("];", rust.indexOf("pub const PAGES")));
    expect([...list.matchAll(/^\s+"(\w+)",$/gm)].map((m) => m[1])).toEqual(ids);
    expect(new Set(ids).size).toBe(ids.length);
  });
  it("have something on them, and a hue", () => {
    // The first two are part of the window itself.
    for (const p of PAGES.filter((p) => p.id !== "overview" && p.id !== "features")) {
      expect(bodies[p.id] ? existsSync(bodies[p.id]) : p.keys?.length > 0, p.id).toBe(true);
      expect(PAGE[p.id], p.id).toBeTruthy();
    }
    expect(Object.keys(bodies).filter((id) => !ids.includes(id))).toEqual([]);
  });
  it("name shortcuts that exist, each on one page", () => {
    const known = new Set([...read(join(host, "hotkeys.rs")).matchAll(/(?:_action\(\s*|\bid: )"(\w+)"/g)].map((m) => m[1]));
    const all = PAGES.flatMap((p) => p.keys ?? []);
    expect(all.filter((k) => !known.has(k))).toEqual([]);
    expect(new Set(all).size).toBe(all.length);
  });
});

describe("functions", () => {
  const modules = [...read(join(src, "../../../crates/core/src/module.rs")).matchAll(/^\s{4}\w+, "(\w+)", "/gm)].map((m) => m[1]);
  it("have one tile each, which leads to a page of theirs", () => {
    expect(modules.length).toBeGreaterThan(10);
    expect(TILES.map(([id]) => id).sort()).toEqual([...modules].sort());
    for (const [id, , page] of TILES) expect(pageOf(page).module, page).toBe(id);
  });
  it("are known wherever a page needs one, and tell what goes along with them", () => {
    for (const p of PAGES) if (p.module) expect(modules, p.id).toContain(p.module);
    expect(along(pageOf("search"))).toEqual(["다이얼", "링 메뉴"]);
    expect(along(pageOf("files"))).toEqual([]);
    expect(along(pageOf("panel"), false)).toContain("Dock");
    expect(along(pageOf("panel"), false)).not.toContain("메뉴 막대");
  });
});

describe("single settings", () => {
  it("are on pages that exist", () => {
    for (const [page, name] of SETTINGS) expect(ids, name).toContain(page);
    const keys = SETTINGS.map(([page, name]) => `${page} ${name}`);
    expect(keys.filter((k, i) => keys.indexOf(k) !== i)).toEqual([]);
  });
  it("stand on their page under the name they are found by", () => {
    /** The words of a page with the parts it is made of. */
    const words = (path, seen = new Set()) => {
      if (seen.has(path)) return "";
      seen.add(path);
      const text = read(path);
      return text + [...text.matchAll(/from "(\.[^"]+\.svelte)"/g)].map((m) => resolve(dirname(path), m[1])).filter(existsSync).map((part) => words(part, seen)).join("");
    };
    // Those of the edges and of the dial are looked for once there is something on their pages.
    const empty = (path) => !/<\w/.test(read(path).split("</script>").at(-1));
    const missing = SETTINGS.filter(([page, name]) => bodies[page] && !empty(bodies[page]) && !words(bodies[page]).includes(name));
    expect(missing).toEqual([]);
  });
});

describe("the search", () => {
  const names = (q, mac) => find(q, mac).map((h) => `${h.of ? `${h.of} > ` : ""}${h.name}`);
  it("finds by the name first and by what people call it after that", () => {
    expect(names("스크린샷")[0]).toBe("스크린샷");
    expect(names("가장 어두울 때")[0]).toBe("다이얼 > 가장 어두울 때");
    expect(names("밝기")).toContain("다이얼");
    expect(names("앨범 픽셀")[0]).toBe("음악 > 앨범 픽셀");
    expect(names("알람")).toContain("오늘 설정");
    expect(names("다크")).toContain("모양 > 화면 모드");
    expect(names("ㅌㄹㅍㄷ")[0]).toBe("트랙패드");
  });
  it("says each thing once, and nothing for nothing", () => {
    const all = names("보관 기간");
    expect(all).toEqual(["오늘 설정 > 보관 기간", "복사 기록 > 보관 기간"]);
    expect(find("  ")).toEqual([]);
    expect(find("없는말없는말")).toEqual([]);
  });
  it("offers updates only on Windows", () => {
    expect(names("업데이트", true)).toEqual([]);
    expect(names("업데이트", false)).toContain("일반 > 업데이트 확인");
    expect(names("자동 업데이트", false)).toContain("일반 > 하루에 한 번 자동으로 확인");
  });
  it("leaves out on Windows what is only on the Mac", () => {
    expect(names("메뉴 막대")).toContain("메뉴 막대");
    expect(names("메뉴 막대", false).join()).not.toContain("메뉴 막대");
  });
});
