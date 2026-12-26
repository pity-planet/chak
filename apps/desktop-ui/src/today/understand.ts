/**
 * What a line written by hand is meant to become, by plain rules: an appointment, something to do, a timer, an alarm,
 * a day to count to, a habit, a note or a sum. Whatever fits nothing is something to do, so no line is ever lost.
 */
import type { TimerPlan } from "../lib/api";
import { dayOf } from "./dates";

export type Meant =
  | { kind: "sum"; text: string }
  | { kind: "timer"; plan: TimerPlan }
  | { kind: "alarm"; time: string; date: string | null; weekdays: boolean[]; label: string }
  | { kind: "event"; title: string; day: string; start: string | null; end: string | null }
  | { kind: "check"; title: string; due: string | null }
  | { kind: "habit"; title: string; weekdays: boolean[] }
  | { kind: "day"; title: string; date: string; repeat: "none" | "yearly" }
  | { kind: "note"; text: string }
  /** The beginning of something that still lacks its time. */
  | { kind: "unfinished"; of: "alarm" | "timer" };

const NONE = () => Array<boolean>(7).fill(false);
const two = (n: number) => String(n).padStart(2, "0");
const NUMBERS: Record<string, number> = { 한: 1, 하나: 1, 두: 2, 세: 3, 네: 4, 다섯: 5, 여섯: 6, 일곱: 7, 여덟: 8, 아홉: 9, 열: 10, 열한: 11, 열두: 12, 십: 10, 이십: 20, 삼십: 30, 사십: 40, 오십: 50, 십오: 15, 이십오: 25, 사십오: 45, 오: 5, 삼: 3, 일: 1 };
/** Longest first, so that 열두 is not read as 열. */
const WORDS = Object.keys(NUMBERS).sort((a, b) => b.length - a.length).join("|");
const N = `(\\d+(?:\\.\\d+)?|${WORDS})`;
const value = (s: string) => NUMBERS[s] ?? Number(s);
/** Between words, and never in the middle of one. */
const FROM = "(?:^|(?<=[\\s,(]))";

// ---- sums
const UNITS = "mm|cm|m|km|in|ft|yd|mi|자|mg|g|kg|t|oz|lb|근|돈|m2|m²|평|ha|acre|ml|mL|l|L|cup|gal|홉|되|C|F|K|°C|°F|m/s|km/h|mph|kn|KB|MB|GB|TB|KiB|MiB|GiB|TiB|밀리미터|센티미터|미터|킬로미터|인치|피트|야드|마일|그램|킬로그램|톤|온스|파운드|제곱미터|헥타르|에이커|밀리리터|리터|섭씨|화씨|켈빈";
function sum(t: string): string | null {
  const s = t.replace(/\s*[=＝]\s*$/, "").replaceAll("＋", "+").replaceAll("x", "*").replaceAll("X", "*");
  if (new RegExp(`^-?\\d[\\d.,]*\\s*(${UNITS})\\s+(?:in\\s+)?(${UNITS})$`).test(t)) return t;
  if (/^[\d\s.,+\-−*×/÷%^()]+$/.test(s)) {
    // A telephone number or a date is no sum, and a number alone is none either.
    if (/^0\d+(?:-\d+)+$/.test(s) || /^\d{4}-\d{1,2}-\d{1,2}$/.test(s) || !/[\d)]\s*[+\-−*×/÷%^]/.test(s)) return null;
    return /[+\-−*×/÷^(.,\s]$/.test(s) ? null : s;
  }
  return /^(?:sqrt|abs|round|floor|ceil|ln|log|sin|cos|tan)\(.*\)$/.test(t) ? t : null;
}

// ---- how long
const LENGTH = new RegExp(`${FROM}(?:(반)\\s*시간|${N}\\s*시간(?!표)(?:\\s*(반)|\\s*${N}\\s*분)?|${N}\\s*분(?!위|야|기|석|류|리|당|할)(?:\\s*${N}\\s*초)?|${N}\\s*초(?!밥|기|등|대|안))`);
function seconds(m: RegExpExecArray): number {
  const [, half, h, more, hm, min, ms, s] = m;
  if (half) return 1800;
  if (h) return Math.round((value(h) + (more ? 0.5 : 0)) * 3600 + (hm ? value(hm) * 60 : 0));
  return min ? Math.round(value(min) * 60 + (ms ? value(ms) : 0)) : value(s ?? "0");
}

// ---- which day
const WEEK = ["월", "화", "수", "목", "금", "토", "일"];
const plus = (d: Date, days: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);
const real = (y: number, m: number, d: number) => { const x = new Date(y, m - 1, d); return x.getMonth() === m - 1 && x.getDate() === d ? x : null; };
/** Weekday from Monday. */
const weekday = (d: Date) => (d.getDay() + 6) % 7;
/** What may hang on a time without belonging to the name. */
const TAIL = "(?:까지|부터|에는|에|날)?(?=$|[\\s,])";
interface Found { date: Date; at: number; length: number; said: string }
function day(t: string, now: Date): Found | null {
  const today = plus(now, 0);
  const rules: [RegExp, (m: RegExpExecArray) => Date | null][] = [
    [new RegExp(`${FROM}(\\d{4})(?:-|\\.\\s?|/|년\\s*)(\\d{1,2})(?:-|\\.\\s?|/|월\\s*)(\\d{1,2})(?:일|\\.)?${TAIL}`), (m) => real(+m[1]!, +m[2]!, +m[3]!)],
    [new RegExp(`${FROM}(내년\\s*)?(\\d{1,2})(?:월\\s*|/)(\\d{1,2})일?${TAIL}`), (m) => {
      const y = now.getFullYear() + (m[1] ? 1 : 0), d = real(y, +m[2]!, +m[3]!);
      return d && !m[1] && d < today ? real(y + 1, +m[2]!, +m[3]!) : d;
    }],
    [new RegExp(`${FROM}(?:내일\\s*모레|모레)${TAIL}`), () => plus(now, 2)],
    [new RegExp(`${FROM}글피${TAIL}`), () => plus(now, 3)],
    [new RegExp(`${FROM}(?:내일|낼|명일)${TAIL}`), () => plus(now, 1)],
    [new RegExp(`${FROM}(?:오늘|금일)${TAIL}`), () => today],
    [new RegExp(`${FROM}(?:(\\d+)일|(하루)|(이틀)|(사흘)|(나흘)|(일주일)|(\\d+)주(?:일)?)\\s*(?:뒤|후)${TAIL}`), (m) => plus(now, m[1] ? +m[1] : m[2] ? 1 : m[3] ? 2 : m[4] ? 3 : m[5] ? 4 : m[6] ? 7 : 7 * +m[7]!)],
    [new RegExp(`${FROM}(이번\\s*주|다음\\s*주|다다음\\s*주|담주)\\s*(?:([월화수목금토일])(?:요일)?|(주말))${TAIL}`), (m) => {
      const weeks = m[1]!.startsWith("이번") ? 0 : m[1]!.startsWith("다다음") ? 2 : 1, on = m[3] ? 5 : WEEK.indexOf(m[2]!);
      return plus(now, on - weekday(now) + 7 * weeks);
    }],
    [new RegExp(`${FROM}(?:다음\\s*주|담주)${TAIL}`), () => plus(now, 7 - weekday(now))],
    [new RegExp(`${FROM}(?:이번\\s*)?주말${TAIL}`), () => plus(now, weekday(now) === 6 ? 0 : 5 - weekday(now))],
    [new RegExp(`${FROM}([월화수목금토일])요일${TAIL}`), (m) => plus(now, (WEEK.indexOf(m[1]!) - weekday(now) + 7) % 7)],
    [new RegExp(`${FROM}(?<!월\\s*)(다음\\s*달\\s*)?(\\d{1,2})일${TAIL}`), (m) => {
      const month = now.getMonth() + 1 + (m[1] ? 1 : 0), y = now.getFullYear() + (month > 12 ? 1 : 0), d = real(y, ((month - 1) % 12) + 1, +m[2]!);
      if (m[1] || (d && d >= today)) return d;
      return real(now.getFullYear() + (now.getMonth() === 11 ? 1 : 0), ((now.getMonth() + 1) % 12) + 1, +m[2]!);
    }],
  ];
  for (const [rule, date] of rules) {
    const m = rule.exec(t), d = m && date(m);
    if (m && d) return { date: d, at: m.index, length: m[0].length, said: m[0] };
  }
  return null;
}

// ---- at what time
interface Hour { h: number; m: number; /** Said to the full: with 오전 or 오후, or in 24 hours. */ sure: boolean; /** Belongs to the night after the day. */ next: boolean }
const PART = "(오전|오후|아침|점심|저녁|밤|새벽|낮|am|pm|AM|PM)";
const TIME = `(?:${PART}\\s*)?(?:(\\d{1,2})\\s*:\\s*(\\d{2})|(\\d{1,2}|열두|열한|열|한|두|세|네|다섯|여섯|일곱|여덟|아홉)\\s*시(?!간|작|험|장|계|청|립|내|외|도|민|댁|스|리|즌|골|음|금|끄)(?:\\s*(\\d{1,2})\\s*분|\\s*(반))?)|(정오|자정)`;
const CLOCK = new RegExp(`${FROM}(?:${TIME})(?:\\s*(?:부터|에서|~|-|–)\\s*(?:${TIME}))?(?:까지|부터|쯤|경|에는|에|정각)?(?=$|[\\s,])`);
function hour(m: (string | undefined)[], at: number): Hour | null {
  const [part, h1, m1, h2, m2, half, word] = m.slice(at, at + 7);
  if (word) return { h: word === "정오" ? 12 : 0, m: 0, sure: true, next: word === "자정" };
  if (h1 === undefined && h2 === undefined) return null;
  let h = value(h1 ?? h2 ?? "0");
  const min = Number(m1 ?? m2 ?? (half ? 30 : 0));
  if (h > 24 || min > 59) return null;
  if (h === 24) return { h: 0, m: min, sure: true, next: true };
  if (!part) return { h, m: min, sure: h === 0 || h > 12 || /^0/.test(h1 ?? h2 ?? ""), next: false };
  if (/오전|아침|새벽|am/i.test(part)) return { h: h % 12 + (h > 12 ? 12 : 0), m: min, sure: true, next: false };
  // Twelve at night and what comes after it is already the next day.
  if (part === "밤" && (h === 12 || h < 5)) return { h: h % 12, m: min, sure: true, next: true };
  if (/점심|낮/.test(part) ? h < 8 : h < 12) h += 12;
  return { h, m: min, sure: true, next: false };
}

const EVERY = new RegExp(`${FROM}(?:(매일|날마다)|(평일|주중)(?:마다|에)?|주말(마다)|매주\\s*([월화수목금토일](?:요일)?(?:\\s*[,·]?\\s*[월화수목금토일](?:요일)?(?=[\\s,·월화수목금토일]|$))*)|([월화수목금토일])요일(마다))(?=$|\\s)`);
/** Ends of a request to a helper: the wish is clear without them. */
const PLEASE = /\s*(?:을|를|로|으로)?\s*(?:추가|등록|저장|설정)?\s*(?:해|넣어|잡아|알려|만들어|맞춰|켜|울려|깨워|적어|재|시작해)\s*(?:줘|줘요|주세요|놔|둬)[.!]?$/;
/** Nouns that end like the name of a deed. */
const NOUN = /(?:경기|비행기|이야기|얘기|위기|전기|일기|악기|무기|세탁기|청소기|중기|후기|전반기|상반기|하반기|분기|초기|학기|연기|감기|휴가기|만기|정기|보기 드문)$/;
const deed = (t: string) => /기$/.test(t) && !NOUN.test(t);
const YEARLY = /(생일|기념일|제사|기일)/;

export function understand(line: string, now: Date): Meant | null {
  const whole = line.trim().replace(/\s+/g, " ");
  if (!whole) return null;
  const figures = sum(whole);
  if (figures !== null) return { kind: "sum", text: figures };
  const noted = /^메모\s*[:：]?\s+(.+)$/.exec(whole) ?? /^메모[:：](.+)$/.exec(whole);
  if (noted) return { kind: "note", text: noted[1]!.trim() };

  // ---- a time that runs
  const clean = whole.replace(/^지금부터\s+/, "").replace(PLEASE, "").trim() || whole;
  const long = LENGTH.exec(clean);
  if (/^스톱\s*워치(?:\s*시작)?$/.test(clean)) return { kind: "timer", plan: { kind: "stopwatch" } };
  if (/^(?:뽀모도로|포모도로)(?:\s*시작)?$/.test(clean)) return { kind: "timer", plan: { kind: "pomodoro", workSeconds: 1500, restSeconds: 300, rounds: 4 } };
  const around = long && `${clean.slice(0, long.index)} ${clean.slice(long.index + long[0].length)}`.trim();
  if (long && around !== null) {
    const s = seconds(long);
    if (s >= 1 && s <= 86_400 && /^(?:타이머|동안)?\s*(?:동안|뒤|후|뒤에|후에|만)?\s*(?:타이머|시작|집중|공부|알림)?\s*(?:시작)?$/.test(around)) return { kind: "timer", plan: { kind: "countdown", seconds: s } };
    if (s >= 1 && s <= 86_400 && /^(?:동안|만)?\s*(?:쉬기|쉬는 시간|쉬자|쉴래|휴식|쉼)$/.test(around)) return { kind: "timer", plan: { kind: "break", seconds: s } };
    // From now on, with something to be told then: that has to ring.
    const later = /^(?:뒤에?|후에?)\s*(.*)$/.exec(clean.slice(long.index + long[0].length).trim());
    if (long.index === 0 && later && s >= 60 && s <= 86_400) {
      const at = new Date(now.getTime() + s * 1000);
      return { kind: "alarm", time: `${two(at.getHours())}:${two(at.getMinutes())}`, date: dayOf(at), weekdays: NONE(), label: later[1]!.replace(/^알람\s*|\s*알람$/, "").trim() };
    }
  }
  if (/^타이머(?:\s*시작)?$/.test(clean)) return { kind: "unfinished", of: "timer" };

  // ---- a time of the day
  let rest = clean;
  const take = (at: number, length: number) => { rest = `${rest.slice(0, at)} ${rest.slice(at + length)}`.replace(/\s+/g, " ").trim(); };
  const every = EVERY.exec(rest);
  let weekdays = NONE();
  if (every) {
    const [all, daily, workdays, weekend, some, one] = every;
    weekdays = daily ? NONE().map(() => true) : workdays ? NONE().map((_, i) => i < 5) : weekend ? NONE().map((_, i) => i > 4) : WEEK.map((d) => (some ?? one ?? "").replaceAll("요일", "").includes(d));
    take(every.index, all.length);
  }
  const repeated = weekdays.includes(true);
  const rings = /(?:^|\s)(?:알람|기상)(?=$|\s|으로|을)/.test(rest) || /깨워/.test(whole);
  const found = repeated ? null : day(rest, now);
  if (found) take(found.at, found.length);
  const clock = CLOCK.exec(rest);
  const from = clock && hour(clock, 1), to = clock && hour(clock, 8);
  if (clock && from) take(clock.index, clock[0].length);
  const until = /까지$/.test(found?.said ?? "") || /까지$/.test(!to && clock ? clock[0] : "");
  const name = rest.replace(/^(?:에|에는|,)\s+/, "").replace(/\s*(?:이|가)?\s*(?:있어|있음|있다)[.!]?$/, "").trim();

  const counted = /\s*(?:디데이|d-?\s?day)\s*/i;
  if (found && (counted.test(name) || YEARLY.test(name)) && !from) {
    const title = name.replace(counted, " ").trim() || "D-day";
    return { kind: "day", title, date: dayOf(found.date), repeat: YEARLY.test(name) ? "yearly" : "none" };
  }

  if (rings || (from && !found && !name) || (repeated && from)) {
    if (!from) return { kind: "unfinished", of: "alarm" };
    const label = name.replace(/(?:^|\s)알람(?:을|으로)?(?=$|\s)/, " ").replace(/\s+/g, " ").trim().slice(0, 60);
    let { h } = from, ahead = from.next ? 1 : 0;
    if (!from.sure && !found && !repeated) {
      // The next time a clock on the wall shows it.
      const minutes = now.getHours() * 60 + now.getMinutes(), shows = [h % 12, h % 12 + 12].find((x) => x * 60 + from.m > minutes);
      h = shows ?? h % 12;
    } else if (!from.sure && h >= 1 && h < 5) h += 12;
    const time = `${two(h)}:${two(from.m)}`;
    if (repeated) return { kind: "alarm", time, date: null, weekdays, label };
    let on = plus(found?.date ?? now, ahead);
    if (!found && !ahead && (h * 60 + from.m) <= now.getHours() * 60 + now.getMinutes()) on = plus(now, 1);
    return { kind: "alarm", time, date: dayOf(on), weekdays: NONE(), label };
  }
  if (repeated) return name ? { kind: "habit", title: name, weekdays } : null;

  if (from) {
    const said = ({ h, m, sure, next }: Hour, after: number | null) => {
      if (sure || h === 12) return (next ? 24 : 0) * 60 + h * 60 + m;
      // By the words around it, then by what people do at that hour.
      if (after !== null) { const a = h * 60 + m; return a > after ? a : a + 720; }
      const evening = /저녁|회식|야식|술/.test(name) && h >= 5, morning = /아침|조식|조회/.test(name) && h >= 5;
      let out = (h < 7 && !morning) || evening ? h + 12 : h;
      if (out < 12 && dayOf(found?.date ?? now) === dayOf(now) && !morning && out * 60 + m <= now.getHours() * 60 + now.getMinutes() && (out + 12) * 60 + m > now.getHours() * 60 + now.getMinutes()) out += 12;
      return out * 60 + m;
    };
    let start = said(from, null), on = found?.date ?? plus(now, 0);
    if (!found && start <= now.getHours() * 60 + now.getMinutes()) on = plus(now, 1);
    if (start >= 1440) { start -= 1440; on = plus(on, 1); }
    let title = name;
    const during = LENGTH.exec(title);
    let end = to ? said(to, start) : null;
    if (!to && during && /^(?:\s*동안)?(?=$|\s)/.test(title.slice(during.index + during[0].length))) {
      end = start + Math.round(seconds(during) / 60);
      title = `${title.slice(0, during.index)} ${title.slice(during.index + during[0].length).replace(/^\s*동안/, "")}`.replace(/\s+/g, " ").trim();
    }
    // By a time, and something to do: not an appointment.
    if (until) return { kind: "check", title: title || whole, due: dayOf(on) };
    const clockOf = (n: number) => `${two(Math.floor(n / 60))}:${two(n % 60)}`;
    return { kind: "event", title: title || "일정", day: dayOf(on), start: clockOf(start), end: end !== null && end > start && end < 1440 ? clockOf(end) : null };
  }
  if (found) {
    if (!name) return { kind: "event", title: "일정", day: dayOf(found.date), start: null, end: null };
    if (until || deed(name)) return { kind: "check", title: name, due: dayOf(found.date) };
    return { kind: "event", title: name, day: dayOf(found.date), start: null, end: null };
  }
  return { kind: "check", title: whole.replace(/^(?:할 ?일|투두)\s*[:：]?\s+/, "").replace(/\s*(?:할 ?일에|할 ?일로|할 ?일)?\s*(?:추가|등록)해?\s?(?:줘|주세요)[.!]?$/, "").trim() || whole, due: null };
}
