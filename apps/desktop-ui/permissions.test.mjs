/**
 * Every window may ask the host for what its own page uses and for nothing else: apps/desktop-host/src/windows.json.
 * The pages are read here with everything they import, and the list has to fit exactly. One command missing and a button
 * silently does nothing; one too many and a page may do what it is not for.
 */
import { existsSync, readdirSync, readFileSync, writeFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const src = join(here, "src");
const host = join(here, "../desktop-host/src");
const api = join(src, "lib/api.ts");
const read = (path) => readFileSync(path, "utf8");
const wrong = (path, what) => new Error(`${relative(here, path)}: ${what}`);

/** Files of ours that come along with this one. What only lends its types is gone in the built page. */
function imports(path, source) {
  const found = [];
  for (const m of source.matchAll(/\b(?:from|import(?:\s*\()?)\s*["']([^"'\n]+)["']/g)) {
    const spec = m[1];
    if (/^(svelte|@tauri-apps)(\/|$)/.test(spec) || spec.endsWith(".css")) continue;
    if (/\b(?:import|export)\s+type\s+[\w$*\s{},]+$/.test(source.slice(0, m.index))) continue;
    if (!spec.startsWith(".")) throw wrong(path, `where is ${spec}?`);
    const base = resolve(dirname(path), spec);
    const file = [base, `${base}.ts`, join(base, "index.ts")].find((p) => existsSync(p) && statSync(p).isFile());
    if (!file) throw wrong(path, `where is ${spec}?`);
    found.push(file);
  }
  return found;
}

/** The text of the argument that begins here. */
function argument(source, at) {
  let depth = 0;
  let quote = "";
  for (let i = at; i < source.length; i++) {
    const c = source[i];
    if (quote) {
      if (c === "\\") i++;
      else if (c === quote) quote = "";
    } else if (`"'\``.includes(c)) quote = c;
    else if ("([{".includes(c)) depth++;
    else if ((c === "," && !depth) || (")]}".includes(c) && !depth--)) return source.slice(at, i).trim();
  }
  return "";
}

/** Every command a file sends. A name that is not written out has to be of a type that lists the names. */
function commands(path, source) {
  if (path === api) return [];
  const names = [];
  for (const m of source.matchAll(/\bcall\s*(?:<[^()]*?>\s*)?\(/g)) {
    const what = argument(source, m.index + m[0].length);
    const literal = /^["']([a-z]+\.[a-z_]+)["']$/.exec(what);
    const typed = /^[\w$]+$/.test(what) && [...source.matchAll(new RegExp(`\\b${what}\\s*:\\s*((?:"[a-z]+\\.[a-z_]+"\\s*\\|?\\s*)+)`, "g"))];
    if (literal) names.push(literal[1]);
    else if (typed && typed.length === 1) names.push(...typed[0][1].match(/[a-z]+\.[a-z_]+/g));
    else throw wrong(path, `which command is call(${what})?`);
  }
  // Under another name, handed on, or past `call`: a command sent like that would not be seen here.
  const code = source.replace(/\/\*[\s\S]*?\*\/|(^|\s)\/\/.*$/gm, "").replace(/\bimport\s*(type\s*)?\{[^}]*\}/g, (list) => (/\bcall\s+as\b/.test(list) ? "call as" : ""));
  if (/\bcall\b(?!\s*[(<])/.test(code)) throw wrong(path, "`call` is used without being called");
  if (/\binvoke\b|__TAURI/.test(code)) throw wrong(path, "only lib/api.ts speaks to the host");
  return names;
}

/** All commands of a page, with what it is made of. */
function used(entry) {
  const seen = new Set();
  const names = new Set();
  const visit = (path) => {
    if (seen.has(path)) return;
    seen.add(path);
    const source = read(path);
    commands(path, source).forEach((n) => names.add(n));
    imports(path, source).forEach(visit);
  };
  visit(entry);
  return names;
}

const main = join(src, "main.ts");
const start = read(main);
/** The page of every window, by the label of the window. */
const pages = Object.fromEntries([...start.matchAll(/(\w+): \(\) => import\("(\.\/\w+\.svelte)"\)/g)].map((m) => [m[1], join(src, m[2])]));
const table = JSON.parse(read(join(host, "windows.json")));

test("each window may do exactly what its page does", () => {
  expect(Object.keys(table).sort()).toEqual(Object.keys(pages).sort());
  // main.ts itself runs in every window; the pages it can load do not.
  const shell = imports(main, start).filter((p) => !Object.values(pages).includes(p)).flatMap((p) => [...used(p)]);
  for (const [window, page] of Object.entries(pages)) {
    const wanted = [...new Set([...shell, ...commands(main, start), ...used(page)])].sort();
    // After a page has changed: `OL_WRITE=1 vitest run permissions` writes the list anew, to be read before it is kept.
    if (process.env.OL_WRITE) table[window] = wanted;
    expect(table[window], window).toEqual(wanted);
  }
  if (process.env.OL_WRITE) writeFileSync(join(host, "windows.json"), `${JSON.stringify(table, null, 2)}\n`);
});

test("what the list names exists in the host", () => {
  const rust = readdirSync(host).filter((f) => f.endsWith(".rs") && f !== "selftest.rs").map((f) => read(join(host, f))).join("\n");
  const strange = [...new Set(Object.values(table).flat())].filter((n) => !rust.includes(`"${n}"`));
  expect(strange).toEqual([]);
});

test("names are found however they are written", () => {
  const page = join(src, "Some.svelte");
  const of = (text) => commands(page, text);
  expect(of(`const a = await call("notes.export", {}); void call( 'items.put' , { kind: "note" })`)).toEqual(["notes.export", "items.put"]);
  expect(of(`(name: "timer.pause" | "timer.reset") => act(async () => { take(await call(name, {})); })`)).toEqual(["timer.pause", "timer.reset"]);
  expect(of(`import { call, type Spend } from "./lib/api";\n// a call for help\ntype C = Parameters<typeof call<"control.set">>[1];`)).toEqual([]);
  for (const hidden of [`call(on ? "a.b" : "c.d", {})`, `call(name, {})`, `import { call as ask } from "./lib/api"`, `const ask = call;`, `latest(call, 60)`, `invoke("dispatch", {})`]) {
    expect(() => of(hidden), hidden).toThrow();
  }
  // Text of ours in quotes does not end the name early or late.
  expect(argument(`f("a,b", { c: [1, 2] }), 3)`, 0)).toBe(`f("a,b", { c: [1, 2] })`);
});
