import { expect, it } from "vitest";
import { CORNER } from "./drop";
import { readFileSync, readdirSync } from "node:fs";

function sources(root, extension) {
  const dir = new URL(root, import.meta.url);
  return Object.fromEntries(readdirSync(dir, { recursive: true })
    .filter(file => extension.test(file) && !file.includes(".test."))
    .map(file => {
      const path = file.replaceAll("\\", "/");
      return ["../" + path, readFileSync(new URL(path, dir), "utf8")];
    }));
}
const pages = sources("../", /\.(svelte|css|ts)$/);
const native = sources("../../../../crates/platform-windows/src/", /\.rs$/);

it("gets type from one Windows font sheet and one native loader", () => {
  expect(Object.keys(native).length).toBeGreaterThan(10);
  for (const [file, source] of Object.entries({ ...pages, ...native })) {
    if (file.endsWith("/fonts/windows.css") || file.endsWith("/typography.rs")) {
      expect(source).toContain("Pretendard Variable");
      continue;
    }
    // macOS uses the system face. Windows overrides this declaration in fonts/windows.css.
    const body = source.replace('--ui-font: -apple-system, "Apple SD Gothic Neo", sans-serif;', "");
    expect(body, file).not.toMatch(/Pretendard|Segoe UI|Malgun Gothic|SF Pro|Cascadia Mono|Arial|Tahoma|Calibri|Noto Sans|Roboto|font-family:\s*["']/i);
    for (const rule of body.matchAll(/(?:^|[;{])\s*font-family\s*:\s*([^;}]+)/gim)) {
      expect(rule[1].trim(), file).toMatch(/^(?:var\(--ui-font\)|inherit|system-ui|sans-serif|monospace)$/);
    }
    for (const rule of body.matchAll(/(?:^|[;{])\s*font\s*:\s*([^;}]+)/gim)) {
      expect(rule[1].trim(), file).toMatch(/^(?:inherit|.*\bvar\(--ui-font\))$/);
    }
    for (const call of body.matchAll(/CreateFontW\(([^;]+)\);/g)) {
      expect(call[1], file).toContain("typography::face()");
    }
  }
  expect(pages["../app.css"]).toMatch(/button,\s*select,\s*input\s*\{\s*font:\s*inherit/);
});

it("only flattens the joined side of a window", () => {
  expect(CORNER).toBeGreaterThan(0);
  expect(native["../typography.rs"]).toContain('include!("../../../apps/desktop-ui/src/look/corner.json")');
  expect(pages["../main.ts"]).toContain('setProperty("--corner", CORNER + "px")');
  for (const [name, source] of Object.entries(pages)) {
    for (const rule of source.matchAll(/([^{}]+)\{[^{}]*?border-(?:(?:top|bottom|start|end)-(?:left|right|start|end)-)?radius\s*:\s*([^;}]+)/gi)) {
      const value = rule[2].trim();
      if (!/(^|[\s/])0(?:\.0+)?(?:px|%|rem|em)?(?=[\s/!]|$)/i.test(value)) continue;
      const selector = rule[1];
      const k = "var(--corner)";
      if (name === "../Pip.svelte" && selector.includes(".pip.left")) expect(value).toBe("0 " + k + " " + k + " 0");
      else if (name === "../Pip.svelte" && selector.includes(".pip.right")) expect(value).toBe(k + " 0 0 " + k);
      else if (name === "../MenuBar.svelte" && selector.includes(".hang")) expect(value).toBe("0 0 " + k + " " + k);
      else if (name === "../Shelf.svelte" && selector.includes(".ground")) expect(value).toBe(k + " " + k + " 0 0");
      else if (name === "../DockLook.svelte" && selector.includes(".glass")) expect(value).toBe(k + " " + k + " 0 0");
      // Board squares and stacked cards are contiguous playing surfaces.
      else if (name.endsWith("/games/Chess.svelte") && selector.trim() === ".board button") expect(value).toBe("0");
      else if (name.endsWith("/games/Solitaire.svelte") && /\.under$|\.table button:not\(:last-child\)$/.test(selector.trim())) expect(value).toBe("8px 8px 0 0");
      else throw new Error(name + " " + selector + " " + value);
    }
  }
});
