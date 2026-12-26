const INITIALS = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";

function initialOf(ch: string): string {
  const n = ch.charCodeAt(0) - 0xac00;
  return n >= 0 && n < 11172 ? (INITIALS[Math.floor(n / 588)] ?? ch) : ch;
}

/** Lower is better, null means no match. Initials such as "ㅅㅈ" find "설정". */
export function score(query: string, text: string): number | null {
  const q = query.normalize("NFC").toLowerCase().replace(/\s+/g, "");
  const t = text.normalize("NFC").toLowerCase().replace(/\s+/g, "");
  if (!q) return 0;
  const at = t.indexOf(q);
  if (at >= 0) return at;
  if ([...q].every((c) => INITIALS.includes(c))) {
    const i = [...t].map(initialOf).join("").indexOf(q);
    if (i >= 0) return 100 + i;
  }
  return null;
}

export function filterBy<T>(items: T[], query: string, text: (item: T) => string): T[] {
  return items
    .map((item) => ({ item, s: score(query, text(item)) }))
    .filter((x): x is { item: T; s: number } => x.s !== null)
    .sort((a, b) => a.s - b.s)
    .map((x) => x.item);
}
