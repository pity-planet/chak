import { call, type Audio, type Brightness } from "./api";
import { latest } from "./throttle";

export type Target = "volume" | "brightness";

/**
 * Shared by the dial and the slider. `shown` follows the finger; `actual` is only ever what the system read back.
 */
export class Control {
  target = $state<Target>("volume");
  audio = $state<Audio | null>(null);
  display = $state<Brightness | null>(null);
  min = $state(0);
  shown = $state<number | null>(null);
  pending = $state(false);
  problem = $state("");

  actual = $derived(this.target === "volume" ? (this.audio?.level ?? null) : (this.display?.level ?? null));
  value = $derived(this.shown ?? this.actual);
  name = $derived(this.target === "volume" ? (this.audio?.device ?? "소리 출력") : (this.display?.name ?? "화면"));

  /** Both follow the finger: only the newest level is sent, and never more often than the system can take it. */
  #volume = latest<number>(async (level) => this.#send({ target: "volume", level }), 60);
  #light = latest<{ displayId: string; level: number }>(async (to) => this.#send({ target: "brightness", ...to }), 60);

  async load() {
    try {
      const s = await call("control.get", {});
      this.audio = s.audio;
      // The screen the dial is on, or else the first one whose light can be turned.
      this.display = s.brightness?.find((b) => b.displayId === s.displayId) ?? s.brightness?.find((b) => b.level !== null) ?? s.brightness?.[0] ?? null;
      this.min = s.minBrightness;
      this.problem =
        this.target === "volume" ? (s.audioError ?? (s.audio?.level == null ? "이 출력 장치는 음량을 조절할 수 없습니다." : "")) : (s.brightnessError ?? this.display?.reason ?? "");
    } catch (e) {
      this.problem = e instanceof Error ? e.message : "상태를 불러오지 못했습니다.";
    }
  }

  /** Another output took over, or somebody pressed a volume key. */
  heard(audio: Audio) {
    this.audio = audio;
    if (this.target === "volume" && !this.pending) this.problem = audio.level === null ? "이 출력 장치는 음량을 조절할 수 없습니다." : "";
  }

  switchTo(target: Target) {
    this.target = target;
    this.shown = null;
    void this.load();
  }

  set(level: number) {
    if (this.actual === null) return;
    const clean = Math.min(1, Math.max(this.target === "brightness" ? this.min : 0, level));
    this.shown = clean;
    if (this.target === "volume") {
      // Louder means audible again, as with the keys.
      if (this.audio?.muted && clean > (this.actual ?? 0)) void this.mute();
      return this.#volume(clean);
    }
    const displayId = this.display?.displayId;
    if (displayId) this.#light({ displayId, level: clean });
  }

  async mute() {
    if (this.audio?.muted == null) return;
    await this.#send({ target: "mute", muted: !this.audio.muted });
  }

  async #send(args: Parameters<typeof call<"control.set">>[1]) {
    this.pending = true;
    try {
      const r = await call("control.set", args);
      if (r.audio) this.audio = r.audio;
      if (r.level !== undefined && this.display) this.display = { ...this.display, level: r.level };
      this.problem = "";
      if ("level" in args && this.shown === args.level) this.shown = null;
    } catch (e) {
      this.shown = null;
      this.problem = e instanceof Error ? e.message : "조절하지 못했습니다.";
    } finally {
      this.pending = false;
    }
  }
}
