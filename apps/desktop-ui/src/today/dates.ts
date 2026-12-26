/** Days of the calendar on the wall. */
/** Local calendar day, as people mean it. */
export function dayOf(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
export const today = () => dayOf(new Date());
export function tomorrow(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  return dayOf(d);
}

/** The day after some days. */
export function dayAfter(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() + days);
  return dayOf(d);
}
/** A day as people say it: 오늘, 내일, 모레, and then its date. */
export function dayName(day: string): string {
  const near = ["오늘", "내일", "모레"].find((_, i) => dayAfter(i) === day);
  if (near) return near;
  const d = new Date(`${day}T00:00`);
  return d.toLocaleDateString("ko-KR", { month: "long", day: "numeric", weekday: "short", ...(d.getFullYear() === new Date().getFullYear() ? {} : { year: "numeric" }) });
}
