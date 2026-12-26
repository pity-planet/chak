/** Quiet background sounds, worked out here from noise. No recordings: the app ships none and plays nobody's. */
export const SOUNDS = [["rain", "빗소리", "배경 소리"], ["fire", "모닥불 소리", "배경 소리"], ["night", "풀벌레 소리", "배경 소리"], ["wind", "바람 소리", "배경 소리"], ["brown", "브라운 노이즈", "배경 소리"]] as const;
export type Sound = (typeof SOUNDS)[number][0];

/** A small repeatable random number between 0 and 1. */
function dice(seed: number) {
  let s = seed >>> 0 || 1;
  return () => { s = (Math.imul(s, 1664525) + 1013904223) >>> 0; return s / 4294967296; };
}

/** One loop of the sound. Its end runs into its start, so it can go round without a click. */
export function make(kind: Sound, rate: number, seconds = 12, seed = 7): Float32Array {
  const n = Math.floor(rate * seconds), lap = Math.floor(rate * 0.5);
  const raw = new Float32Array(n + lap);
  const r = dice(seed);
  let low = 0, lower = 0, high = 0;
  const drops: { at: number; f: number; a: number; len: number }[] = [];
  const count = { rain: 70, fire: 9, night: 0, wind: 0, brown: 0 }[kind];
  for (let i = 0; i < count * seconds; i++) drops.push({ at: Math.floor(r() * raw.length), f: kind === "rain" ? 1800 + r() * 4200 : 900 + r() * 2600, a: r() ** 3 * (kind === "rain" ? 0.22 : 0.8), len: kind === "rain" ? 0.004 + r() * 0.008 : 0.002 + r() * 0.01 });
  for (let i = 0; i < raw.length; i++) {
    const white = r() * 2 - 1, t = i / rate;
    low += (white - low) * 0.02;
    lower += (white - lower) * 0.004;
    high += (white - high) * 0.35;
    if (kind === "rain") raw[i] = (white - high) * 0.16 + high * 0.1 + low * 0.5;
    else if (kind === "fire") raw[i] = lower * 3.4 + low * 0.5;
    else if (kind === "wind") raw[i] = (low * 1.8 + lower * 2.2) * (0.55 + 0.3 * Math.sin((2 * Math.PI * t) / (seconds / 2)) + 0.15 * Math.sin((2 * Math.PI * 5 * t) / seconds + 1));
    else if (kind === "brown") raw[i] = lower * 4.6;
    else {
      // Two crickets that never quite agree, over a breath of air.
      const chirp = (f: number, every: number, off: number) => { const p = (t + off) % every; return p < 0.42 && p % 0.07 < 0.035 ? Math.sin(2 * Math.PI * f * t) * Math.sin((Math.PI * (p % 0.07)) / 0.035) : 0; };
      raw[i] = low * 0.35 + chirp(4300, 1.2, 0) * 0.05 + chirp(4750, 1.5, 0.6) * 0.035;
    }
  }
  for (const d of drops) for (let k = 0; k < d.len * 6 * rate && d.at + k < raw.length; k++) raw[d.at + k] = (raw[d.at + k] ?? 0) + Math.sin((2 * Math.PI * d.f * k) / rate) * d.a * Math.exp(-k / (d.len * rate));
  const out = raw.slice(0, n);
  for (let i = 0; i < lap; i++) { const k = i / lap; out[i] = (raw[i] ?? 0) * Math.sqrt(k) + (raw[n + i] ?? 0) * Math.sqrt(1 - k); }
  let top = 0;
  for (const v of out) top = Math.max(top, Math.abs(v));
  return top > 0 ? out.map((v) => (v / top) * 0.7) : out;
}

/** Plays one sound at a time. Stopped means gone: no context, no thread, no work. */
export class Player {
  #ctx: AudioContext | null = null;
  #gain: GainNode | null = null;
  async play(kind: Sound) {
    await this.stop();
    const ctx = new AudioContext();
    const data = make(kind, ctx.sampleRate);
    const buffer = ctx.createBuffer(1, data.length, ctx.sampleRate);
    buffer.getChannelData(0).set(data);
    const source = ctx.createBufferSource();
    source.buffer = buffer;
    source.loop = true;
    const gain = ctx.createGain();
    gain.gain.setValueAtTime(0, ctx.currentTime);
    gain.gain.linearRampToValueAtTime(0.5, ctx.currentTime + 1.2);
    source.connect(gain).connect(ctx.destination);
    source.start();
    this.#ctx = ctx;
    this.#gain = gain;
  }
  async stop() {
    const ctx = this.#ctx, gain = this.#gain;
    this.#ctx = this.#gain = null;
    if (!ctx || !gain) return;
    gain.gain.cancelScheduledValues(ctx.currentTime);
    gain.gain.setTargetAtTime(0, ctx.currentTime, 0.08);
    await new Promise((r) => setTimeout(r, 300));
    await ctx.close();
  }
}
