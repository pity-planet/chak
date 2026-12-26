/** Picks the particle that fits the last sound of a name: 계산기를, 사전을. Names that do not end in Hangul are read by their last digit or letter. */
const PAIRS = { 을: "를", 이: "가", 은: "는", 과: "와" } as const;
const CLOSED = /[013678lmnrLMNR]$/;
export function josa(name: string, closed: keyof typeof PAIRS): string {
  const last = name.replace(/[^\p{L}\p{N}]+$/u, "").at(-1) ?? "";
  const code = last.charCodeAt(0) - 0xac00;
  const shut = code >= 0 && code < 11172 ? code % 28 !== 0 : CLOSED.test(last);
  return name + (shut ? closed : PAIRS[closed]);
}
