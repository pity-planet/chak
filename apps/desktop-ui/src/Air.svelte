<script lang="ts">
  /**
   * A drop that falls off the frame of the screen and becomes a window, and the way back, on Windows. As `drip.rs` does it
   * on the Mac for a window that cannot be cut: that window takes the place of the drop when it has arrived. This one is
   * clear, lets every click through and is only there while something moves.
   */
  import { onMount } from "svelte";
  import { call, subscribe, type AirDrop } from "./lib/api";
  import { asDrop, BACK, body, COVER, css, Form, GATHER, gathered, GO, hidden, HOME, neck, onto, placed, TAKEN, TURN, type Drop } from "./look/drop";
  import { DropLight, lit, type Aim } from "./look/lamp";
  import type { Hue } from "./look/light";
  import { follow } from "./look/paint";

  let drop: HTMLElement;
  let run: Run | null = null;
  const tell = (turn: number, what: string) => void call("air.tell", { turn, what }).catch(() => {});

  class Run {
    step: "gather" | "go" | "fade" | "cover" | "back" | "home" | "over" = "over";
    private since = 0;
    private last = 0;
    private frame = 0;
    private readonly place;
    private readonly home: Drop;
    private readonly snap: number;
    private readonly root: { at: number };
    private readonly form: Form;
    private readonly light: DropLight | null = null;
    way: AirDrop;
    constructor(way: AirDrop) {
      this.way = way;
      this.place = onto(way.side, way.line);
      this.home = asDrop(way.side, way.line, way.frame);
      this.form = new Form(way.way === "come" ? hidden(way.at) : this.home);
      this.root = { at: way.way === "come" ? way.at : (this.home[0]! + this.home[1]!) / 2 };
      // Early enough for both ends to be drawn back by the time the drop arrives.
      this.snap = Math.min(90, Math.max(9, this.home[2]! * 0.6));
      drop.replaceChildren();
      if (way.glow && lit()) {
        const start = this.place(way.at, -30);
        const from: Aim = way.way === "come" ? { ...this.there(), x: start[0], y: start[1], rest: 0 } : this.there();
        this.light = new DropLight(innerWidth, innerHeight, way.glow.hue as Hue, from, [], 0.95);
        drop.append(this.light.canvas);
      }
    }
    /** The light where the window has its own. */
    private there(): Aim {
      const [x, y, w, h] = this.way.frame, g = this.way.glow!;
      return { x: x + w * g.x, y: y + h * g.y, rx: w * g.rx, ry: h * g.ry, rest: g.rest };
    }
    private near(away: number, rest: number): Aim { const p = this.place(this.way.at, away); return { x: p[0], y: p[1], rx: 95, ry: 85, rest }; }
    private begin(step: Run["step"], now: number) { this.step = step; this.since = now; }
    /** How far it still is from where it goes, in points. */
    private left(now: number) {
      const [at, speed] = this.form.now(now), most = Math.min(this.home[1]! - this.home[0]!, this.home[3]! - this.home[2]!) / 2;
      return Math.max(Math.abs(at[4]! - this.home[4]!) * Math.max(0, most - this.way.radius) * 0.3, ...[0, 1, 2, 3].map((i) => Math.abs(at[i]! - this.home[i]!) + Math.abs(speed[i]!) * 0.02));
    }
    leave(now: number) { this.begin("go", now); this.form.go(this.home, GO, now); this.light?.aim(this.there()); }
    back(now: number) { this.begin("back", now); this.form.go(gathered(this.way.at, this.home[2]!), BACK, now); this.light?.aim(this.near(22, 0.55)); }
    take(now: number) { this.begin("home", now); this.form.go(hidden(this.way.at), HOME, now); this.light?.aim({ ...this.near(-60, 0) }); }
    start() {
      const now = performance.now() / 1000;
      drop.style.transition = "none";
      if (this.way.way === "come") {
        drop.style.opacity = "1";
        this.begin("gather", now);
        this.form.go(gathered(this.way.at, this.home[2]!), GATHER, now);
        this.light?.aim(this.near(22, 0.55));
      } else {
        drop.style.opacity = "0";
        this.begin("cover", now);
        requestAnimationFrame(() => { drop.style.transition = `opacity ${COVER}s linear`; drop.style.opacity = "1"; });
      }
      this.last = now;
      this.tick(now);
    }
    /** The same way, told the other direction. */
    turn(way: AirDrop) {
      const now = performance.now() / 1000;
      this.way = way;
      if (way.way === "come") { if (this.step === "back" || this.step === "home") this.leave(now); }
      else if (this.step === "gather") { tell(way.turn, "covered"); this.take(now); }
      else if (this.step === "go") { tell(way.turn, "covered"); this.back(now); }
    }
    stop() { cancelAnimationFrame(this.frame); this.step = "over"; drop.style.clipPath = "inset(50%)"; drop.replaceChildren(); }
    private tick(now: number) {
      const { radius, at, turn, frame } = this.way, t = now - this.since;
      if (this.step === "gather" && t > TURN) this.leave(now);
      else if (this.step === "go" && this.left(now) < 4 + 0.006 * Math.max(frame[2], frame[3])) {
        this.begin("fade", now);
        tell(turn, "arrived");
        drop.style.transition = "opacity 150ms cubic-bezier(0.4, 0, 0.6, 1) 140ms";
        drop.style.opacity = "0";
      } else if (this.step === "fade" && t > 0.34) { this.stop(); tell(turn, "done"); return; }
      else if (this.step === "cover" && t > COVER + 0.03) { tell(turn, "covered"); this.back(now); }
      else if (this.step === "back" && t > TAKEN) this.take(now);
      else if (this.step === "home" && t > 0.3) { this.stop(); tell(turn, "done"); return; }
      const d = this.form.now(now)[0];
      drop.style.clipPath = css([body(this.place, d, radius), ...neck(d, radius, at, this.snap, this.root).map((p) => placed(this.place, p))]);
      this.light?.step(Math.min(0.05, Math.max(0.001, now - this.last)));
      this.last = now;
      this.frame = requestAnimationFrame((n) => this.tick(n / 1000));
    }
  }
  const same = (a: AirDrop, b: AirDrop) => a.side === b.side && a.frame.every((v, i) => Math.abs(v - b.frame[i]!) < 1);
  function take(way: AirDrop | null) {
    if (!way || way.turn <= (run?.way.turn ?? -1)) return;
    if (run && run.step !== "over" && run.step !== "fade" && same(run.way, way)) { run.turn(way); return; }
    run?.stop();
    run = new Run(way);
    run.start();
  }
  onMount(() => {
    const paint = follow(["theme", "contrast", "palette"]);
    const ask = () => void call("air.ask", {}).then(take, () => {});
    const stop = subscribe(({ type, payload }) => { if (type === "air.drop") take(payload as AirDrop); }, ask);
    void stop.then(ask);
    return () => { paint(); run?.stop(); void stop.then((f) => f()); };
  });
</script>

<div class="drop" bind:this={drop}></div>

<style>
  .drop { position: fixed; inset: 0; isolation: isolate; clip-path: inset(50%); background: var(--shell); }
</style>
