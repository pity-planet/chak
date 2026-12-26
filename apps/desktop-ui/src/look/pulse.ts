/**
 * What moves a scene: four levels of the sound, low to high, and the beat, softened to the pace of the eye. The host sends
 * them while music plays and may be measured. When nothing comes, the levels swell gently by themselves.
 */
export class Pulse {
  /** Low, middle, high, highest, and the beat. */
  readonly level = new Float32Array(5);
  /** Runs on and never jumps, faster while there is more to hear. */
  phase = 0;
  private readonly wanted = new Float32Array(5);
  /** Seconds since the host last said something. */
  private quiet = Infinity;

  hear(levels: readonly number[]) {
    for (let i = 0; i < 5; i++) this.wanted[i] = Math.min(1, Math.max(0, levels[i] ?? 0));
    this.quiet = 0;
  }
  /** Nothing is heard, so the light only drifts. */
  get alone() { return this.quiet > 1.5; }
  /** How often this has to be drawn. */
  readonly rate = () => (this.alone ? SLOW : SOUND);
  step(seconds: number) {
    this.quiet += seconds;
    const alone = this.alone;
    for (let i = 0; i < 5; i++) {
      const to = !alone ? this.wanted[i]! : i === 4 ? 0 : 0.36 + 0.16 * Math.sin(this.phase * (0.5 + i * 0.17) + i * 1.9);
      const now = this.level[i]!;
      // Up at once with the sound, down slowly after it.
      const pace = alone ? 1.2 : to > now ? 16 : i === 4 ? 6 : 4.2;
      this.level[i] = now + (to - now) * (1 - Math.exp(-pace * seconds));
    }
    this.phase += seconds * (0.55 + 0.9 * this.level[1]! + 0.5 * this.level[4]!);
  }
}

/** Pictures a second: enough for something that is pulled, for sound, and for light that only drifts. */
export const QUICK = 30, SOUND = 20, SLOW = 6;

/**
 * Calls `draw` until it is stopped, with the seconds since the last time and as often as `rate` says. In between nothing
 * wakes up, and everything that runs at the same rate draws into the same picture of the screen.
 */
export function run(draw: (seconds: number) => void, rate: () => number = () => QUICK): () => void {
  let frame = 0, wait = 0, stopped = false, last = performance.now();
  const next = () => {
    const gap = 1000 / rate(), now = performance.now();
    // The place after the one just drawn, which may have come a little before its time. Woken a few milliseconds early,
    // since the picture of the screen is still to come.
    wait = window.setTimeout(() => (frame = requestAnimationFrame(turn)), Math.max(0, (Math.round(now / gap) + 1) * gap - now - 6));
  };
  const turn = (now: number) => {
    // After a pause it goes on from where it was, and does not catch up.
    draw(Math.min(0.25, Math.max(0, now - last) / 1000));
    last = now;
    if (!stopped) next();
  };
  frame = requestAnimationFrame(turn);
  return () => { clearTimeout(wait); cancelAnimationFrame(frame); stopped = true; };
}
