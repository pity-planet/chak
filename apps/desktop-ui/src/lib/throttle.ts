/** Sends at most one value at a time and never faster than `gapMs`; the last value always goes out. */
export function latest<T>(send: (value: T) => Promise<void>, gapMs: number) {
  let waiting: { value: T } | null = null;
  let busy = false;
  async function pump() {
    if (busy) return;
    busy = true;
    while (waiting) {
      const { value } = waiting;
      waiting = null;
      const started = performance.now();
      await send(value);
      const rest = gapMs - (performance.now() - started);
      if (rest > 0) await new Promise((r) => setTimeout(r, rest));
    }
    busy = false;
  }
  return (value: T) => {
    waiting = { value };
    void pump();
  };
}

/** Change of angle in degrees along the shorter way, so passing the top does not jump. */
export function turn(from: number, to: number): number {
  return ((to - from + 540) % 360) - 180;
}
