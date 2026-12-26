<script lang="ts">
  import { onMount, tick as rendered } from "svelte";
  import Pair from "./Pair.svelte";
  import { ask, onLink, onNews, phone, why, type AgentSession, type Controls, type HostState, type LauncherApp, type PhoneState, type RemoteProject, type TimerPlan, type TimerView, type Track } from "./link";
  import Dots from "../../src/look/Dots.svelte";
  import Pix, { type Pic } from "../../src/look/Pix.svelte";
  import { josa } from "../../src/lib/josa";
  import { dragQueue } from "./controls";
  import { flow, light, push } from "../../src/look/light.svelte";
  let visible = $state(!document.hidden);

  let me = $state<PhoneState | null>(null);
  let host = $state<HostState | null>(null);
  let apps = $state<LauncherApp[] | null>(null);
  let pairing = $state(false);
  let choosing = $state(false);
  /** The computer whose button was pressed once. */
  let leaving = $state<number | null>(null);
  let editing = $state(false);
  let projects = $state<RemoteProject[]>([]);
  /** One screen at a time, each filled with one colour. */
  const PAGES = [["control", "조절", "volume"], ["open", "앱", "grid"], ["now", "상태", "timer"]] as const satisfies readonly (readonly [string, string, Pic])[];
  let page = $state<(typeof PAGES)[number][0]>("control");
  let notice = $state("");
  let target = $state<"volume" | "brightness">("volume");
  /** What the finger asks for until the computer has answered. */
  let wish = $state<number | null>(null);
  let minutes = $state(10);
  let tick = $state(0);

  const online = $derived(me?.link.state === "online");
  const linkText = $derived.by(() => {
    const l = me?.link;
    if (!l || l.state === "none") return "";
    if (l.state === "connecting") return "컴퓨터 찾는 중";
    if (l.state === "left") return "연결 해제됨";
    if (l.state === "online") return host?.locked ? "컴퓨터가 잠겨 있음" : host?.paused ? "컴퓨터에서 일시 정지됨" : "연결됨";
    if (l.state === "offline") return "연결이 끊겨 다시 찾는 중";
    return "연결이 거절됨";
  });

  // ---- widgets the user can choose and order; kept on the phone
  const ALL = [["timer", "타이머"], ["agents", "AI 작업"], ["media", "음악"], ["schedule", "일정"], ["battery", "컴퓨터 배터리"]] as const;
  type Widget = (typeof ALL)[number][0];
  const saved = (): Widget[] => {
    try {
      const v: unknown = JSON.parse(localStorage.getItem("widgets") ?? "null");
      if (Array.isArray(v)) return v.filter((x): x is Widget => ALL.some(([id]) => id === x));
    } catch { /* an unreadable list counts as none */ }
    return ["timer", "agents", "media"];
  };
  let widgets = $state<Widget[]>(saved());
  const keep = (next: Widget[]) => { widgets = next; localStorage.setItem("widgets", JSON.stringify(next)); };
  const move = (id: Widget, by: number) => {
    const from = widgets.indexOf(id);
    const next = widgets.filter((w) => w !== id);
    next.splice(Math.max(0, from + by), 0, id);
    keep(next);
  };
  const nameOf = (id: Widget) => ALL.find(([x]) => x === id)?.[1] ?? "";

  async function act(work: () => Promise<unknown>) {
    notice = "";
    try { await work(); } catch (e) { notice = why(e); }
  }
  $effect(() => {
    if (!visible || !notice) return;
    const t = setTimeout(() => (notice = ""), 3500);
    return () => clearTimeout(t);
  });

  let heard = 0;
  function takeTimer(v: TimerView) {
    if (host) host.timer = v;
    heard = performance.now();
  }
  let generation = 0;
  async function refresh() {
    const current = ++generation;
    const state = await ask("state", {});
    if (current !== generation) return;
    host = state;
    heard = performance.now();
    const list = await ask("launcher.list", {}).catch(() => null);
    if (current !== generation) return;
    apps = list;
    const groups = await ask("projects.list", {}).catch(() => []);
    if (current === generation) projects = groups;
  }
  async function selectPage(id: typeof page) {
    const index = (value: typeof page) => PAGES.findIndex(([key]) => key === value);
    const direction = Math.sign(index(id) - index(page));
    page = id;
    editing = choosing = false;
    await rendered();
    if (direction) flow(direction, 0);
  }
  onMount(() => {
    const stops = [
      onLink((l) => {
        const was = me?.link.state;
        if (me) me.link = l;
        if (l.state === "online" && was !== "online") void act(refresh);
        if (l.state !== "online") {
          generation++;
          resetDrag();
          host = apps = null;
          projects = [];
        }
      }),
      onNews((kind, payload) => {
        if (!host) return;
        if (kind === "timer.changed") takeTimer(payload as TimerView);
        else if (kind === "agent.changed") host.agents = payload as AgentSession[];
        else if (kind === "media.changed") host.track = payload as Track | null;
        else if (kind === "presence.locked") {
          host.locked = (payload as { locked: boolean }).locked;
          // A locked computer keeps to itself what is personal, so all of it is asked for again.
          if (!host.locked) void act(refresh);
        }
        else if (kind === "app.paused") host.paused = (payload as { paused: boolean }).paused;
        else if (kind === "control.changed") takeControl(payload as Partial<{ audio: Controls["audio"]; displayId: string; level: number }>);
      }),
    ];
    void act(async () => {
      me = await phone.state();
      if (me.link.state === "online") await refresh();
    });
    function visibility() {
      visible = !document.hidden;
      document.documentElement.toggleAttribute("data-hidden", !visible);
      if (!visible) { resetDrag(); notice = ""; }
      void act(() => phone.visible(visible));
    }
    visibility();
    document.addEventListener("visibilitychange", visibility);
    return () => {
      document.removeEventListener("visibilitychange", visibility);
      resetDrag();
      stops.forEach((s) => void s.then((f) => f()));
    };
  });
  $effect(() => {
    if (!visible || !online || host?.locked || host?.paused || page !== "now" || editing || choosing || pairing ||
        !widgets.includes("timer") || host?.timer?.phase !== "running") return;
    tick = performance.now();
    const clock = setInterval(() => tick = performance.now(), 1000);
    return () => clearInterval(clock);
  });

  // ---- volume and brightness: the right half of the screen is the one, the left half the other
  type Target = "volume" | "brightness";
  const screen = $derived(host?.control?.brightness?.find((b) => b.level !== null) ?? null);
  const actual = $derived({ volume: host?.control?.audio?.level ?? null, brightness: screen?.level ?? null });
  const shown = (t: Target) => (wish !== null && target === t ? wish : actual[t]);
  const free = $derived(visible && online && !!host && !host.locked && !host.paused);
  function takeControl(v: Partial<{ audio: Controls["audio"]; displayId: string; level: number }>) {
    if (!host?.control) return;
    if (v.audio) host.control.audio = v.audio;
    const b = host.control.brightness?.find((x) => x.displayId === v.displayId);
    if (b && v.level !== undefined) b.level = v.level;
  }
  async function send(level: number, kind: Target) {
    if (!free) return;
    const current = generation;
    const id = screen?.displayId;
    try {
      const result = kind === "volume" ? await ask("control.set", { target: "volume", level })
        : id ? await ask("control.set", { target: "brightness", displayId: id, level }) : {};
      if (current === generation) takeControl(result);
    } catch (e) { notice = why(e); }
    // Only when the finger has not moved on meanwhile.
    if (target === kind && wish === level) wish = null;
  }
  const live = dragQueue<number>((v) => send(v, "volume"), 50);
  let rest = 0;
  function set(t: Target, v: number) {
    if (target !== t) { target = t; wish = null; }
    const lowest = t === "brightness" ? (host?.control?.minBrightness ?? 0.05) : 0;
    const level = Math.min(1, Math.max(lowest, v));
    wish = level;
    if (t === "volume") return live.put(level);
    // The display takes its time, so it hears only where the finger came to rest.
    clearTimeout(rest);
    rest = window.setTimeout(() => void send(level, "brightness"), 220);
  }
  /** What the finger is doing, shown large in the middle: a level, or which way the desktop goes. */
  let doing = $state<{ kind: Target | "previous" | "next" } | null>(null);
  let quiet = 0;
  let cancelTouch: (() => void) | undefined;
  function resetDrag() {
    cancelTouch?.();
    live.cancel();
    clearTimeout(rest);
    clearTimeout(quiet);
    doing = wish = null;
  }
  const calm = () => { if (!visible) return; clearTimeout(quiet); quiet = window.setTimeout(() => (doing = null), 1400); };
  const desktop = (direction: "previous" | "next") => { doing = { kind: direction }; calm(); void act(() => ask("desktop.step", { direction })); };
  /** Up and down sets the level of that half; a quick stroke sideways changes the desktop. */
  function touch(e: PointerEvent, t: Target) {
    if (!e.isPrimary) return;
    cancelTouch?.();
    const el = e.currentTarget as HTMLElement;
    const from = { x: e.clientX, y: e.clientY, v: actual[t] };
    let way: "level" | "side" | null = null;
    el.setPointerCapture(e.pointerId);
    const move = (p: PointerEvent) => {
      if (!free) return;
      push(el, p.movementX * 12, p.movementY * 12);
      const dx = p.clientX - from.x, dy = p.clientY - from.y;
      if (!way && Math.hypot(dx, dy) > 12) way = Math.abs(dx) > Math.abs(dy) * 1.3 ? "side" : "level";
      if (way === "level" && from.v !== null) { clearTimeout(quiet); doing = { kind: t }; set(t, from.v - dy / (el.clientHeight * 0.8)); }
    };
    const cleanup = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("lostpointercapture", cleanup);
      cancelTouch = undefined;
      calm();
    };
    const end = (p: PointerEvent) => {
      cleanup();
      const dx = p.clientX - from.x;
      if (free && way === "side" && Math.abs(dx) > 60) desktop(dx > 0 ? "previous" : "next");
    };
    cancelTouch = cleanup;
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", end);
    el.addEventListener("lostpointercapture", cleanup);
  }
  function level(e: KeyboardEvent, t: Target) {
    const by = { ArrowUp: 0.05, ArrowRight: 0.05, ArrowDown: -0.05, ArrowLeft: -0.05 }[e.key];
    const v = shown(t);
    if (!by || v === null) return;
    e.preventDefault(); doing = { kind: t }; set(t, v + by); calm();
  }
  const mute = () => act(async () => { const a = host?.control?.audio; if (a?.muted != null) takeControl(await ask("control.set", { target: "mute", muted: !a.muted })); });
  const openApp = (a: LauncherApp) => act(async () => { await ask("apps.launch", { id: a.id }); a.running = true; notice = `${josa(a.name, "을")} 열었습니다.`; });
  const openProject = (p: RemoteProject) => act(async () => { const r = await ask("projects.open", { id: p.id }); notice = r.opened === r.of ? `${p.name}: 모두 열었습니다.` : `${p.name}: ${r.of}개 중 ${r.opened}개를 열었습니다.`; });

  // ---- timer
  const since = $derived((void tick, host?.timer?.phase === "running" ? (performance.now() - heard) / 1000 : 0));
  const time = $derived.by(() => {
    const t = host?.timer;
    if (!t || t.phase === "idle") return null;
    const s = Math.max(0, t.remaining === null ? Math.floor(t.elapsed + since) : Math.ceil(t.remaining - since));
    const pad = (n: number) => String(n).padStart(2, "0");
    return s >= 3600 ? `${Math.floor(s / 3600)}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}` : `${pad(Math.floor(s / 60))}:${pad(s % 60)}`;
  });
  const whole = $derived.by(() => { const p = host?.timer?.plan; return p?.kind === "countdown" ? p.seconds : p?.kind === "pomodoro" ? (host?.timer?.resting ? p.restSeconds : p.workSeconds) : 0; });
  const left = $derived(whole && host?.timer?.remaining != null ? Math.max(0, host.timer.remaining - since) / whole : 0);
  const start = (plan: TimerPlan) => act(async () => takeTimer(await ask("timer.start", { plan })));
  const step = (c: "timer.pause" | "timer.resume" | "timer.reset") => act(async () => takeTimer(await ask(c, {})));

  const words: Record<AgentSession["status"], string> = { started: "시작됨", working: "작업 중", waiting_for_approval: "승인 대기", waiting_for_input: "답변 대기", completed: "완료", failed: "실패", ended: "종료됨", unknown: "알 수 없음" };
  const waiting = $derived(host?.agents.some((a) => !a.stale && a.status.startsWith("waiting")) ?? false);
  const snap = (preset: "left_half" | "right_half" | "maximize" | "center") => act(async () => { const r = await ask("window.snap", { id: null, preset }); if (r.status !== "exact") notice = r.status === "partial" ? "앱이 허용하는 크기까지만" : "이 앱은 창을 옮길 수 없음"; });
</script>

{#if me && (pairing || !me.computers.length)}
  <Pair onpaired={(s) => { me = s; pairing = false; choosing = false; host = null; }} oncancel={me.computers.length ? () => (pairing = false) : null} />
{:else if me}
  <div class="phone">
    <header>
      <button class="who" type="button" aria-expanded={choosing} onclick={() => (choosing = !choosing)}><b>{me.computers[me.current]?.name}</b><span aria-live="polite" class={me.link.state}><i aria-hidden="true"></i>{linkText}</span></button>
      {#if !online && me.link.state !== "connecting"}<button class="round" type="button" aria-label="다시 연결" onclick={() => act(async () => { me = await phone.use(me?.current ?? 0); })}><Pix name="recall" size={18} /></button>
      {:else if online && page === "now"}<button class="round" type="button" aria-label={editing ? "완료" : "편집"} aria-pressed={editing} onclick={() => (editing = !editing)}><Pix name={editing ? "ok" : "settings"} size={18} /></button>{/if}
    </header>

    {#if choosing}
      <section class="sheet">
        {#each me.computers as c, i (i)}
          <div class="line"><button class="btn grow left" type="button" aria-pressed={i === me.current} onclick={() => act(async () => { me = await phone.use(i); host = null; choosing = false; })}>{c.name}</button><button class={["btn", { strong: leaving === i }]} type="button" aria-label={`${c.name} ${leaving === i ? "정말 삭제할까요?" : "삭제"}`} onclick={() => { if (leaving !== i) { leaving = i; return; } leaving = null; void act(async () => { me = await phone.forget(i); host = null; }); }}>{leaving === i ? "정말 삭제할까요?" : "삭제"}</button></div>
        {/each}
        <div class="line">{#if online}<button class="btn grow" type="button" onclick={() => act(async () => { me = await phone.leave(); host = null; choosing = false; })}>연결 해제</button>{/if}<button class="btn grow" type="button" onclick={() => (pairing = true)}>다른 컴퓨터 연결</button></div>
      </section>
    {:else if !online || !host || host.locked || host.paused}
      <div class="empty"><p>{me.link.state === "offline" ? "휴대폰과 컴퓨터가 같은 Wi-Fi에 있는지 확인하세요" : me.link.state === "refused" ? me.link.why : me.link.state === "left" ? "다시 연결하면 바로 사용할 수 있습니다" : host?.locked ? "컴퓨터의 잠금을 해제하세요" : host?.paused ? "컴퓨터에서 일시 정지를 해제하세요" : online ? "상태를 불러오는 중" : "컴퓨터 찾는 중"}</p>
        {#if me.link.state === "left"}<button class="btn strong" type="button" onclick={() => act(async () => { me = await phone.use(me?.current ?? 0); })}>다시 연결</button>{/if}
        {#if online && !host}<button class="btn" type="button" onclick={() => act(refresh)}>새로고침</button>{/if}
        {#if me.link.state === "refused"}<button class="btn" type="button" onclick={() => (pairing = true)}>코드로 다시 연결</button>{/if}</div>
    {:else if page === "control"}
      <div class="surface" {@attach light(() => ({ hue: "sky", x: target === "volume" ? .85 : .15, y: 1 - (shown(target) ?? .5), root: ["left", "right"] }))}>
        {#each [["brightness", "밝기"], ["volume", "음량"]] as const as [t, name] (t)}
          {const v = $derived(shown(t))}
          <div class={["half", t]} role="slider" tabindex={free && v !== null ? 0 : -1} aria-label={v === null ? name + (!host.control ? ", 컴퓨터에서 꺼져 있음" : ", 조절할 수 없음") : name} aria-orientation="vertical" aria-valuemin={t === "brightness" ? Math.round((host.control?.minBrightness ?? .05) * 100) : 0} aria-valuemax="100" aria-valuenow={Math.round((v ?? 0) * 100)} aria-valuetext={`${Math.round((v ?? 0) * 100)}%`} aria-disabled={!free || v === null} onpointerdown={(e) => { if (free) touch(e, t); }} onkeydown={(e) => { if (free) level(e, t); }}>
            <span class="track" aria-hidden="true"><i style:height={`${(v ?? 0) * 100}%`}></i></span>
            <Pix name={t} size={24} />
            <b>{name}</b>
            {#if v !== null}<Dots text={String(Math.round(v * 100))} size={46} />
            {:else}<small>{!host.control ? "컴퓨터에서 꺼져 있음" : "조절할 수 없음"}</small>{/if}
          </div>
        {/each}
      </div>
      <div class="hint"><button type="button" aria-label="이전 데스크톱" onclick={() => desktop("previous")}><Pix name="left" size={14} /></button><span role="status">{doing?.kind === "previous" ? "이전 데스크톱" : doing?.kind === "next" ? "다음 데스크톱" : host.control?.audio?.muted ? "음소거" : "데스크톱"}</span><button type="button" aria-label="다음 데스크톱" onclick={() => desktop("next")}><Pix name="right" size={14} /></button></div>
        <div class="row"><button type="button" aria-label="창 왼쪽 절반" onclick={() => snap("left_half")}><i class="win l"></i></button><button type="button" aria-label="창 최대화" onclick={() => snap("maximize")}><i class="win"></i></button><button type="button" aria-label="창 오른쪽 절반" onclick={() => snap("right_half")}><i class="win r"></i></button>
          {#if host.control?.audio?.muted != null}<button type="button" aria-label="음소거" aria-pressed={host.control.audio.muted} disabled={!free} onclick={mute}><Pix name={host.control.audio.muted ? "mute" : "volume"} size={20} /></button>{/if}</div>
    {:else if page === "open"}
      <div class="scroll">
        {#if apps?.length}<div class="apps">{#each apps as a (a.id)}<button type="button" aria-label={`${a.name} 열기`} onclick={() => openApp(a)}>{#if a.icon}<img src={`data:image/png;base64,${a.icon}`} alt="" />{/if}<span>{a.name}</span>{#if a.running}<i aria-hidden="true"></i>{/if}</button>{/each}</div>
        {:else}<div class="empty"><p>{apps ? "컴퓨터의 ‘앱’ 화면에서 별을 누른 앱이 여기에 표시됩니다" : "앱 목록을 불러올 수 없습니다"}</p></div>{/if}
        {#if projects.length}<h2>프로젝트</h2>{#each projects as p (p.id)}<button class="project" type="button" onclick={() => openProject(p)}><i style:background={p.color}></i>{p.name}</button>{/each}{/if}
      </div>
    {:else}
      <div class="scroll">
        {#if editing}
          <section class="sheet still"><h2>표시할 항목과 순서</h2>
            {#each [...widgets, ...ALL.map(([id]) => id).filter((id) => !widgets.includes(id))] as id (id)}
              <div class="line"><button class="btn grow left" type="button" aria-pressed={widgets.includes(id)} onclick={() => keep(widgets.includes(id) ? widgets.filter((w) => w !== id) : [...widgets, id])}><span aria-hidden="true">{widgets.includes(id) ? "●" : "○"}</span> {nameOf(id)}</button><button class="btn" type="button" aria-label={`${nameOf(id)} 위로`} disabled={!widgets.includes(id) || widgets[0] === id} onclick={() => move(id, -1)}><Pix name="up" size={12} /></button><button class="btn" type="button" aria-label={`${nameOf(id)} 아래로`} disabled={!widgets.includes(id) || widgets.at(-1) === id} onclick={() => move(id, 1)}><Pix name="down" size={12} /></button></div>
            {/each}</section>
        {:else}
          <div class="tiles">
            {#each widgets as id (id)}
              {#if id === "timer"}
                <section class="tile" aria-label="타이머">
                  {#if !host.timer}<small>컴퓨터에서 타이머가 꺼져 있습니다</small>{:else if time}
                    <div class="dome"><svg class="gauge" viewBox="0 0 200 104" aria-hidden="true">{#each { length: 31 } as _, i (i)}<line x1="100" x2="100" y1="6" y2="22" transform={`rotate(${-90 + i * 6} 100 100)`} class={{ lit: i / 30 <= left }} />{/each}</svg><Dots text={time} size={30} /></div>
                    <div class="line mid">{#if host.timer?.phase === "running"}<button type="button" onclick={() => step("timer.pause")}>일시 정지</button>{:else if host.timer?.phase === "paused"}<button type="button" onclick={() => step("timer.resume")}>계속</button>{/if}<button type="button" onclick={() => step("timer.reset")}>{host.timer?.phase === "complete" ? "닫기" : "종료"}</button></div>
                  {:else}<Dots text={String(minutes).padStart(2, "0")} size={56} /><small>분</small>
                    <div class="line mid"><button type="button" aria-label="시간 줄이기" onclick={() => (minutes = Math.max(1, minutes - (minutes > 10 ? 5 : 1)))}><Pix name="minus" size={14} /></button><button type="button" onclick={() => start({ kind: "countdown", seconds: minutes * 60 })}>시작</button><button type="button" aria-label="시간 늘리기" onclick={() => (minutes = Math.min(180, minutes + (minutes >= 10 ? 5 : 1)))}><Pix name="plus" size={14} /></button></div>{/if}
                </section>
              {:else if id === "agents"}
                {const a = $derived(host.agents.find((x) => !x.stale && x.status.startsWith("waiting")) ?? host.agents[0])}
                <section class={{ tile: true, waiting }} aria-label="AI 작업"><span class={["six", { busy: a?.status === "working" && !a.stale }]} aria-hidden="true">{#each { length: 6 } as _, i (i)}<i style:--i={i} style:transform={`rotate(${i * 60}deg) translateY(-19px)`}></i>{/each}</span><small>{a ? "Claude Code" : "AI 작업"}</small><b>{a ? words[a.status] : "작업 없음"}</b><small>{a?.folder ? [a.folder, a.tool].filter(Boolean).join(" · ") : a?.stale ? "오래된 정보" : host.agents.length > 1 ? `외 ${host.agents.length - 1}개` : ""}</small></section>
              {:else if id === "media"}
                <section class="tile wide" aria-label="음악">{#if host.media}<b>{host.track?.title || "재생 중인 곡이 없습니다"}</b><small>{host.track?.artist ?? ""}</small>
                  <div class="line mid"><button type="button" aria-label="이전 곡" onclick={() => act(() => ask("media.control", { action: "previous" }))}><Pix name="back" size={16} /></button><button type="button" aria-label="재생/일시 정지" onclick={() => act(() => ask("media.control", { action: "play_pause" }))}><Pix name={host.track?.state === "playing" ? "pause" : "play"} size={16} /></button><button type="button" aria-label="다음 곡" onclick={() => act(() => ask("media.control", { action: "next" }))}><Pix name="next" size={16} /></button></div>
                  {:else}<small>컴퓨터에서 음악이 꺼져 있습니다</small>{/if}</section>
              {:else if id === "schedule"}
                <section class="tile wide list" aria-label="일정">{#each host.schedule ?? [] as e, i (i)}<p><span>{e.allDay || e.startUnix === null ? "종일" : new Date(e.startUnix * 1000).toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit", hour12: false })}</span><b>{e.title}</b></p>{:else}<small>{host.schedule ? "남은 일정이 없습니다" : "컴퓨터에서 일정이 꺼져 있습니다"}</small>{/each}</section>
              {:else}
                <section class="tile" aria-label="컴퓨터 배터리">{#if host.battery}<Dots text={String(host.battery.percent)} size={56} /><small>% · {host.battery.charging ? "충전 중" : host.battery.plugged ? "전원 연결" : "배터리"}</small>{:else}<small>배터리 없음</small>{/if}</section>
              {/if}
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    {#key page === "control" && free && !choosing}
    <nav aria-label="화면" {@attach page === "control" && free && !choosing ? undefined : light({ hue: "sky", y: 1, root: ["bottom"] })}>{#each PAGES as [id, name, pic] (id)}<button type="button" aria-label={name} aria-current={page === id ? "page" : undefined} onclick={() => selectPage(id)}><Pix name={pic} size={20} /><span>{name}</span></button>{/each}</nav>
    {/key}
    <div class="notice" role="status" aria-live="polite">{notice}</div>
  </div>
{:else}
  <div class="empty" role="status">{notice || "연결 확인 중…"}</div>
{/if}

<style>
  .phone { position: relative; display: flex; flex-direction: column; height: 100%; overflow: auto; padding: env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left); }
  header, .row, nav { flex: none; }
  header { display: flex; align-items: center; gap: 12px; padding: 8px 18px; }
  .who { flex: 1; min-width: 0; display: grid; padding: 0; border: 0; background: none; text-align: left; }
  .who b { overflow: hidden; font-size: 1.3rem; text-overflow: ellipsis; white-space: nowrap; }
  .who span, .hint { color: var(--dim); font-size: .875rem; }
  .who i { display: inline-block; width: 8px; height: 8px; margin-right: 7px; border-radius: 50%; background: var(--wait); }
  .who .online i { background: var(--good); }
  .who .refused i { background: var(--bad); }
  .round, .row button { width: 48px; height: 48px; display: grid; place-items: center; border: 0; border-radius: 50%; background: var(--knob); }
  .surface { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); flex: 1; min-height: max(140px, 8rem); border-radius: 0 0 20px 20px; }
  .half { position: relative; touch-action: none; display: grid; align-content: center; justify-items: center; gap: 8px; padding: 0 20px; text-align: center; outline-offset: -5px; }
  .track { position: absolute; inset: 18px auto 18px 12px; width: 4px; background: var(--line); border-radius: 4px; }
  .volume .track { left: auto; right: 12px; }
  .track i { position: absolute; inset: auto 0 0; background: currentColor; border-radius: inherit; }
  .row { justify-content: center; }
  .row [aria-pressed="true"], nav [aria-current] { background: var(--selected); color: var(--on-selected); }
  .win { width: 24px; height: 18px; border: 2px solid; border-radius: 4px; }
  .win.l { border-left-width: 12px; } .win.r { border-right-width: 12px; }
  .hint { display: flex; align-items: center; justify-content: center; gap: 10px; padding-top: 6px; } .hint button { display: grid; place-items: center; border: 0; background: none; }
  .scroll { flex: 1; min-height: 0; padding: 10px 16px 16px; overflow-y: auto; } h2 { margin: 22px 4px 10px; font-size: 18px; }
  .apps { display: grid; grid-template-columns: repeat(auto-fill, minmax(82px, 1fr)); gap: 14px 6px; padding-top: 8px; } .apps button { position: relative; display: grid; justify-items: center; gap: 7px; min-width: 0; padding: 0; border: 0; background: none; } .apps button:active { transform: scale(0.93); } .apps img { width: 68px; height: 68px; } .apps span { width: 100%; overflow: hidden; font-size: .85rem; text-align: center; text-overflow: ellipsis; white-space: nowrap; } .apps i { position: absolute; bottom: -8px; width: 5px; height: 5px; border-radius: 50%; background: currentColor; }
  .project { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 52px; margin-bottom: 8px; padding: 0 18px; border: 0; border-radius: 18px; background: var(--surface); font-size: 1rem; font-weight: 600; } .project i { width: 14px; height: 14px; border-radius: 50%; box-shadow: 0 0 0 2px var(--line); }
  .tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr)); grid-auto-rows: minmax(196px, max-content); gap: 12px; } .tile { display: grid; align-content: center; justify-items: center; gap: 8px; padding: 20px 12px; border-radius: 20px; background: var(--surface); text-align: center; } .wide { grid-column: 1 / -1; } .tiles .wide { min-height: 150px; }
  .tile b { font-size: 1.3rem; font-weight: 650; } .tile small { min-height: 18px; color: var(--dim); font-size: .875rem; } .tile button { min-width: 46px; min-height: 44px; padding: 0 15px; border: 0; border-radius: 22px; background: var(--knob); font-weight: 600; } .tile button:active { background: var(--hover); } .waiting { box-shadow: inset 0 0 0 4px var(--wait); }
  .dome { position: relative; display: grid; justify-items: center; align-items: end; } .dome > :global(*) { grid-area: 1 / 1; } .gauge { width: 158px; } .gauge line { stroke: var(--line); stroke-width: 3.4; stroke-linecap: round; } .gauge .lit { stroke: var(--text); } .mid { justify-content: center; } .dome + .mid { margin-top: 10px; } .line { display: flex; align-items: center; gap: 8px; }
  .list { justify-items: stretch; gap: 10px; text-align: left; } .list p { display: flex; gap: 14px; margin: 0; } .list span { min-width: 48px; opacity: 0.7; font-variant-numeric: tabular-nums; } .list b { font-size: 1rem; }
  .six { position: relative; width: 54px; height: 54px; margin-bottom: 8px; } .six i { position: absolute; left: 50%; top: 50%; width: 11px; height: 11px; margin: -5.5px; border-radius: 50%; background: currentColor; } .busy { animation: turn 2.4s steps(6) infinite; } .busy i { opacity: calc(0.2 + var(--i) * 0.16); } @keyframes turn { to { transform: rotate(360deg); } } @media (prefers-reduced-motion: reduce) { .busy { animation: none; } }
  .sheet { display: grid; gap: 8px; margin: 4px 16px 8px; padding: 16px; border-radius: 20px; background: var(--surface); z-index: 3; } .still { margin: 0; } .sheet h2 { margin: 0 4px 6px; } .grow { flex: 1; } .left { text-align: left; }
  .empty { display: grid; flex: 1; align-content: center; justify-items: center; gap: 16px; padding: 30px; text-align: center; font-size: 1rem; } .empty p { margin: 0; }
  nav { display: flex; justify-content: center; gap: 6px; padding: 8px 14px 14px; }
  nav:global([data-light]) { border-radius: 20px 20px 0 0; }
  nav button { display: flex; align-items: center; justify-content: center; gap: 6px; min-height: 48px; padding: 0 12px; border: 0; border-radius: 24px; background: var(--surface); font-size: .95rem; font-weight: 600; }
  .notice { position: absolute; bottom: calc(84px + env(safe-area-inset-bottom)); left: 50%; transform: translateX(-50%); width: 85%; pointer-events: none; padding: 13px 18px; border-radius: 20px; background: var(--selected); color: var(--on-selected); }
  .notice:empty { opacity: 0; }
  .sheet, .empty { overflow: auto; min-height: 0; }
  .sheet:not(.still) { flex: 1; align-content: start; }
  .line { flex-wrap: wrap; justify-content: center; }
  .tile, .tile > *, .line { min-width: 0; max-width: 100%; }
  @media (orientation: landscape) and (max-height: 520px) {
    header { padding-block: 4px; }
    .who { display: flex; align-items: center; gap: 12px; }
    .who b { font-size: 1rem; }
    .hint { display: none; }
    .row, nav { padding-block: 4px; }
    nav span { display: none; }
    .half { grid-auto-flow: column; justify-content: center; align-items: center; }
  }
</style>
