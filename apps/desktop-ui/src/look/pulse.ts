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
  step(seconds: number) {
    this.quiet += seconds;
    const alone = this.quiet > 1.5;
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

/** Calls `draw` at most thirty times a second until it is stopped, with the seconds since the last time. */
export function run(draw: (seconds: number) => void): () => void {
  let frame = 0, last = performance.now();
  const turn = (now: number) => {
    frame = requestAnimationFrame(turn);
    // A little under a thirtieth, so that every second picture of the screen counts and not every third.
    if (now - last < 30) return;
    draw(Math.min(0.1, (now - last) / 1000));
    last = now;
  };
  frame = requestAnimationFrame(turn);
  return () => cancelAnimationFrame(frame);
}
