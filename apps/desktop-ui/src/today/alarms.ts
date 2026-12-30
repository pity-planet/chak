/** Words for alarms. Weekdays count from Monday, as in habits. */
export const DAYS = ["월", "화", "수", "목", "금", "토", "일"] as const;
const same = (a: readonly boolean[], on: readonly number[]) => a.every((d, i) => d === on.includes(i));
export function repeats(w: readonly boolean[]): string {
  if (!w.includes(true)) return "한 번";
  if (w.every(Boolean)) return "매일";
  if (same(w, [0, 1, 2, 3, 4])) return "평일";
  if (same(w, [5, 6])) return "주말";
  return DAYS.filter((_, i) => w[i]).join(" ");
}
/** How long it is until a moment, in words. */
export function until(at: number, now: number): string {
  const m = Math.max(0, Math.ceil((at - now) / 60));
  if (m < 1) return "곧";
  if (m < 60) return `${m}분 뒤`;
  if (m < 1440) return `${Math.floor(m / 60)}시간${m % 60 ? ` ${m % 60}분` : ""} 뒤`;
  const h = Math.floor((m % 1440) / 60);
  return `${Math.floor(m / 1440)}일${h ? ` ${h}시간` : ""} 뒤`;
}
export const two = (n: number) => String(n).padStart(2, "0");
/** Hours and minutes turned by some steps, round the clock. */
export const turn = (value: number, by: number, of: number) => (((value + by) % of) + of) % of;

export function alarmSentence({id, label}: {id: string; label: string}): string {
  if (id.startsWith(":")) return `${label} 끝났습니다.`;
  return `${label.replace(/알람$/, "").trim()} 알람이 울렸습니다.`.trim();
}
