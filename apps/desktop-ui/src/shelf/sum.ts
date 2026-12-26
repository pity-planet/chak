/** The pocket calculator of the Dock: one figure, one operation, and what was worked out last. */
export const KEYS: readonly (readonly [string, string, string])[] = [
  ["AC", "모두 삭제", "soft"], ["±", "부호 바꾸기", "soft"], ["%", "퍼센트", "soft"], ["÷", "나누기", "do"],
  ["7", "7", ""], ["8", "8", ""], ["9", "9", ""], ["×", "곱하기", "do"],
  ["4", "4", ""], ["5", "5", ""], ["6", "6", ""], ["−", "빼기", "do"],
  ["1", "1", ""], ["2", "2", ""], ["3", "3", ""], ["+", "더하기", "do"],
  ["0", "0", "wide"], [".", "점", ""], ["=", "계산", "do"],
];
export interface Sum {
  /** What is seen. */
  shown: string;
  /** The first figure and what is to be done with it. */
  held: number | null;
  op: string;
  /** The next digit begins a new figure. */
  over: boolean;
  /** The last operation, so that pressing = again repeats it. */
  last: { op: string; by: number } | null;
  line: string;
  said: string;
}
export const START: Sum = { shown: "0", held: null, op: "", over: true, last: null, line: "", said: "" };
const LONGEST = 12;
/** Without the noise of binary fractions: 0.1 + 0.2 is 0.3. */
export function figure(n: number): string {
  if (!Number.isFinite(n)) return "오류";
  const clean = Number(n.toPrecision(12));
  if (clean !== 0 && (Math.abs(clean) >= 1e13 || Math.abs(clean) < 1e-9)) return clean.toExponential(6).replace(/\.?0+e/, "e").replace("e+", "e");
  return clean.toLocaleString("en-US", { maximumFractionDigits: 10 });
}
const value = (s: string) => Number(s.replaceAll(",", ""));
function work(a: number, op: string, b: number): number {
  switch (op) {
    case "+": return a + b;
    case "−": return a - b;
    case "×": return a * b;
    case "÷": return b === 0 ? NaN : a / b;
    default: return b;
  }
}
export function press(s: Sum, k: string): Sum {
  const now = value(s.shown), broken = Number.isNaN(now);
  if (k === "AC" || (broken && !/^\d$/.test(k))) return { ...START, said: k === "AC" ? "" : s.said };
  if (/^[\d.]$/.test(k)) {
    if (s.over || broken) return { ...s, shown: k === "." ? "0." : k, over: false, line: s.op ? s.line : "" };
    if (k === "." && s.shown.includes(".")) return s;
    if (s.shown.replace(/\D/g, "").length >= LONGEST) return s;
    const raw = s.shown.replaceAll(",", "") + k, [whole = "0", part] = raw.split(".");
    const grouped = `${whole.startsWith("-") ? "-" : ""}${Number(whole.replace("-", "")).toLocaleString("en-US")}`;
    return { ...s, shown: part === undefined ? grouped : `${grouped}.${part}` };
  }
  if (k === "⌫") {
    if (s.over) return s;
    const raw = s.shown.replaceAll(",", "").slice(0, -1);
    return { ...s, shown: raw === "" || raw === "-" ? "0" : raw.endsWith(".") || raw.includes(".") ? raw : figure(Number(raw)) };
  }
  if (k === "±") return { ...s, shown: s.shown.startsWith("-") ? s.shown.slice(1) : now === 0 ? s.shown : `-${s.shown}` };
  // After plus and minus a percent is a part of the first figure: 200 + 10 % is 220.
  if (k === "%") return { ...s, shown: figure(s.held !== null && (s.op === "+" || s.op === "−") ? (s.held * now) / 100 : now / 100), over: true };
  if (k === "=") {
    const op = s.op || s.last?.op, by = s.op ? now : s.last?.by;
    if (!op || by === undefined) return { ...s, over: true };
    const first = s.op ? (s.held ?? 0) : now, out = work(first, op, by);
    const line = `${figure(first)} ${op} ${figure(by)}`;
    return { shown: figure(out), held: null, op: "", over: true, last: { op, by }, line, said: s.line && !s.op ? s.line : s.said };
  }
  // A second operation works out the first; pressing two in a row only changes one's mind.
  const first = s.held !== null && s.op && !s.over ? work(s.held, s.op, now) : now;
  return { ...s, shown: figure(first), held: first, op: k, over: true, line: `${figure(first)} ${k}` };
}
export const spoken = (s: Sum) => `${s.line ? `${s.line} ` : ""}${s.op ? "" : "= "}${s.shown}`;
