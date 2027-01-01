<script lang="ts">
  /** How much of their plans the coding assistants have used: one card for each, with one sentence and at most one button
      while there are no numbers. The shape at the edge of the screen shows the same. */
  import { onMount } from "svelte";
  import { call, subscribe, type Spend } from "./lib/api";
  import { usageRows } from "./lib/usageRows";
  import Toggle from "./settings/Toggle.svelte";
  import { light } from "./look/light.svelte";

  let { act, full = false }: { act: (work: () => Promise<string | void>) => Promise<void>; /** In the settings, with everything that can be chosen. */ full?: boolean } = $props();
  let s = $state<Spend | null>(null);
  let clock = 0;
  let visible = true;
  /** Reads, and while the page is seen reads again every minute: the time until a reset runs on. */
  const load = async () => {
    clearTimeout(clock);
    s = await call("spend.get", {}).catch(() => null);
    clearTimeout(clock);
    if (s?.plans.find(p => p.id === "claude")?.windows.some(Boolean)) feedback = "";
    if (s?.prefs.on && visible && !document.hidden) clock = window.setTimeout(load, 60_000);
  };
  onMount(() => {
    void load();
    const again = () => {
      if (pendingLogin && visible) {
        pendingLogin = false;
        void codexProbe("retry");
      } else if (visible) void load();
    };
    window.addEventListener("focus", again);
    // The window this stands in.
    const seen = full ? "surface.visibility" : "slide.visibility";
    const stop = subscribe(({ type, payload }) => {
      if (type === "spend.login") feedback = "터미널에서 로그인하면 이어서 보여 줍니다";
      if (type === seen) visible = (payload as { visible: boolean }).visible;
      if (type === "spend.changed" || type === "modules.changed" || (type === seen && visible)) void load();
      else if (!visible) clearTimeout(clock);
    }, () => void load());
    return () => { window.removeEventListener("focus", again); visible = false; clearTimeout(clock); void stop.then((f) => f()); };
  });
  const set = (change: Partial<Spend["prefs"]>) => act(async () => { if (!s) return; await call("spend.set", { ...$state.snapshot(s.prefs), ...change }); await load(); });
  const many = (n: number) => (n >= 1e9 ? `${Math.round(n / 1e8)}억` : n >= 1e8 ? `${(n / 1e8).toFixed(1)}억` : n >= 1e4 ? `${Math.round(n / 1e4)}만` : `${n}`);
  const money = (v: number | null) => (v === null ? "알 수 없음" : v >= 100 ? `$${Math.round(v).toLocaleString("en-US")}` : `$${v.toFixed(2)}`);
  const sum = $derived({ tokens: s?.lines.reduce((a, l) => a + l.tokens, 0) ?? 0, cost: s?.lines.reduce((a, l) => a + (l.cost ?? 0), 0) ?? 0 });
  const budget = $derived(String(s?.budgets.filter((b) => b <= (s?.prefs.budget ?? 0)).pop() ?? 0));
  type Plan = Spend["plans"][number] & { agy_tokens?: number | null; tokens?: number | null; action?: "install" | "retry" | "login" | "geminiinstall" | "claudeinstall" | "refresh" | "unavailable" };
  let hidden = $state<string[]>(["codex", "claude", "gemini"].filter(id => localStorage.getItem("spend.hide." + id)));
  let pendingLogin = false;
  function hide(id: string, yes: boolean) {
    if (yes) localStorage.setItem("spend.hide." + id, "yes");
    else localStorage.removeItem("spend.hide." + id);
    hidden = yes ? [...hidden, id] : hidden.filter(x => x !== id);
  }
  const usage = (id: string) => act(async () => {
    await call("spend.probe", { codex: id === "claude" ? "claudeusage" : id === "codex" ? "codexusage" : "geminiusage" });
  });
  const plans = $derived<Plan[]>(s?.plans ?? []);
  /** The one sentence of a card without numbers, or without new ones. */
  const win = navigator.userAgent.includes("Windows");
  let geminiFeedback = $state("");
  let feedback = $state("");
  const probe = () => act(async () => { feedback = "사용량을 확인하고 있습니다."; feedback = await call("spend.probe", {}); await load(); });
  const codexProbe = (codex: "install" | "retry" | "login" | "claudeinstall" | "geminiinstall") => act(async () => {
    await call("spend.probe", { codex });
    pendingLogin = codex === "login";
    await load();
  });
  const words = (p: Plan) => p.state === "connect" ? (p.hint ? "Claude 사용량을 보려면 연결하세요" : "새 숫자를 받으려면 다시 연결하세요") : p.state === "wait" ? "Claude Code에서 한 번 대화하세요" : p.state === "theirs" ? "Claude Code에 다른 상태 표시줄이 있어 숫자를 받을 수 없습니다" : p.state === "use" ? "Codex를 쓰면 숫자가 나타납니다" : "";
  /** An older connection that cannot tell the numbers is made anew by the same press. */
  const connect = () => act(async () => { await call("agent.connect", { connected: true }); await load(); });
  /** The light of a card stands where its five hours are. */
  const glow = (p: Plan) => ({ hue: p.id === "claude" ? "clay" : "teal", x: 0.12 + 0.76 * ((p.windows[0]?.used ?? 0) / 100), y: 0.55, rx: 0.8, ry: 1.1 }) as const;
  const HEIGHTS = [[0, "위"], [0.5, "가운데"], [1, "아래"]] as const;
</script>

{#if s && !s.prefs.on}
  <section class="card" aria-label="AI 사용량" {@attach light("violet")}>
    <b>AI 사용량</b><p>{win ? "기록에서 한도와 토큰 수를 읽고, 기록이 없거나 오래되면 Codex에 한도를 묻습니다." : "이 컴퓨터의 기록을 읽습니다. Gemini 한도는 직접 확인할 때만 조회합니다."}</p>
    <button class="btn strong" type="button" aria-label="AI 사용량 보기" onclick={() => set({ on: true })}>보기</button>
  </section>
{:else if s && (full || plans.some(p => !hidden.includes(p.id)))}
  <section class="spend" aria-label="AI 사용량">
    {#each plans.filter(p => !hidden.includes(p.id)) as p (p.id)}
      <div class="card" role="group" aria-label={p.name} {@attach light(() => glow(p))}>
        <div class="line"><b class="grow">{p.id === "codex" ? "GPT (Codex)" : p.name}</b>{#if win && full}<button class="btn" type="button" onclick={() => hide(p.id,true)}>숨기기</button>{/if}{#if p.age}<small>{p.age}</small>{/if}</div>
        {#each usageRows(!win || p.id === "claude", p.windows) as row (row.name)}
          {const w = $derived(row.value)}
          {#if w}
            <div class="window"><span>{w.name} <strong>{Math.round(w.used)}%</strong></span><small>{w.reset}</small>
              <i role="meter" aria-label={`${p.name} ${w.name} 사용량`} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(w.used)} aria-valuetext={`${Math.round(w.used)}% ${w.reset}`}><b style:width={`${w.used}%`}></b></i></div>
          {:else}
            <div class="window"><span>{row.name}</span><small>아직 받지 못했습니다</small>
              {#if win}<button class="btn" onclick={() => usage("claude")}>사용량 보기</button>{/if}
            </div>
          {/if}
        {/each}
        {#if win || p.id === "gemini"}
          {#if p.agy_tokens != null}<strong>{p.agy_tokens.toLocaleString("ko-KR")} 토큰 <small>Antigravity CLI</small></strong>{/if}
          {#if p.tokens != null}<strong>{p.tokens.toLocaleString("ko-KR")} 토큰{#if p.id === "gemini"} <small>Gemini CLI</small>{/if}</strong>{/if}
          {#if p.action === "claudeinstall" || p.action === "geminiinstall" || p.action === "install"}
            <small role="status">{p.hint}</small>
            <button class="btn strong" onclick={() => codexProbe(p.action as "install" | "geminiinstall" | "claudeinstall")}>설치 안내</button>
          {:else if p.id === "gemini"}
            <small>{p.hint}</small>
            <button class="btn strong" disabled={!win && p.action !== "refresh"} onclick={() => act(async () => { geminiFeedback = "확인 중…"; geminiFeedback = await call("spend.probe", { codex: "geminirefresh" }); await load(); })}>한도 확인</button>
            {#if geminiFeedback}<small role="status">{geminiFeedback}</small>{/if}
          {:else if p.id === "codex"}
            {#if p.hint}<p role="status">{p.hint}</p>{/if}
            {#if p.action === "login"}<button class="btn strong" onclick={() => codexProbe("login")}>로그인</button>
            {:else if p.action === "retry" || p.age}<button class="btn strong" onclick={() => codexProbe("retry")}>{p.action ? "다시 시도" : "새로 고침"}</button>{/if}
          {:else if p.state || p.age}
            <p role="status">{feedback || p.hint || "최근 수치를 확인하세요."}</p>
            <button class="btn strong" onclick={probe}>{p.age ? "새로 고침" : "사용량 확인"}</button>
            <small>Claude Code 사용량을 조금 씁니다</small>
          {/if}
          {#if p.id === "gemini"}
            {#if p.tokens != null || p.agy_tokens != null}
              <p>이 PC에서 CLI별로 대화 토큰을 합산합니다. 웹·앱 사용은 제외합니다.</p>
            {/if}
          {:else}
            <p>{p.id === "codex" ? "이 PC의 Codex 기록과 CLI가 알려 준 한도입니다." : "이 PC의 Claude Code 상태 표시줄에서 받습니다."}</p>
          {/if}
          {#if win && (p.id !== "claude" || p.windows.every(Boolean)) && (p.windows.some(Boolean) || p.tokens != null || p.agy_tokens != null)}
            <button class="btn" onclick={() => usage(p.id)}>{p.id === "gemini" ? "한도 안내" : "공식 사용량"}</button>
          {/if}
        {:else if p.id === "codex"}
          <small>이 컴퓨터의 Codex 기록에서 한도를 읽습니다.</small>
          <button class="btn" onclick={load}>기록 새로 고침</button>
        {:else if words(p)}<p role="status">{words(p)}</p>{/if}
        {#if !win}
        {#if p.state === "connect"}<button class="btn strong" type="button" aria-label="Claude 연결" onclick={connect}>연결</button>{/if}
        {#if p.state === "connect" || p.state === "wait"}<small>{p.state === "connect" ? "터미널의 Claude Code가 알려 주는 숫자입니다. " : ""}Claude 앱만 쓰면 나타나지 않을 수 있습니다</small>{/if}
        {/if}
      </div>
    {/each}
    {#each plans.filter(p => full && hidden.includes(p.id)) as p (p.id)}
      <button type="button" class="btn" onclick={() => hide(p.id,false)}>{p.name} 다시 보기</button>
    {/each}
    <details>
      <summary>자세히</summary>
      <div class="more">
        <div class="seg" role="radiogroup" aria-label="기간">{#each ["오늘", "7일", "30일"] as text, i (text)}<button type="button" role="radio" aria-checked={s.prefs.period === i} onclick={() => set({ period: i })}>{text}</button>{/each}</div>
        {#if s.lines.length}
          <table>
            <thead><tr><th scope="col">모델</th><th scope="col">토큰</th><th scope="col">API 요금</th></tr></thead>
            <tbody>{#each s.lines as l (l.model)}<tr><th scope="row">{l.name}</th><td>{many(l.tokens)}</td><td>{money(l.cost)}</td></tr>{/each}</tbody>
            <tfoot><tr><th scope="row">합계</th><td>{many(sum.tokens)}</td><td>{money(sum.cost)}</td></tr></tfoot>
          </table>
        {:else}<p>이 기간에는 사용 기록이 없습니다</p>{/if}
      </div>
    </details>
  </section>
{/if}
{#if s?.prefs.on && full}
  <div class="group">
    <Toggle name="사용량 초기화 알림" checked={s.prefs.alerts} onchange={(alerts) => set({ alerts })} />
    <Toggle name="사용량 보기" note={win ? "기록이 없거나 10분이 지나면 Codex에 한도를 묻습니다." : "Claude와 Codex는 기록을 읽고, Gemini 한도는 버튼을 누르면 확인합니다."} checked onchange={(on) => set({ on })} />
    <div class="row"><span class="grow">화면에 표시할 위치</span><div class="seg" role="radiogroup" aria-label="화면에 표시할 위치">{#each [["left", "왼쪽"], ["right", "오른쪽"]] as const as [edge, text] (edge)}<button type="button" role="radio" aria-checked={s.prefs.edge === edge} onclick={() => set({ edge })}>{text}</button>{/each}</div></div>
    <div class="row"><span class="grow">높이<span class="why">화면에서 끌어 옮길 수도 있습니다.</span></span><div class="seg" role="radiogroup" aria-label="높이">{#each HEIGHTS as [height, text] (height)}<button type="button" role="radio" aria-checked={Math.abs(s.prefs.height - height) < 0.05} onclick={() => set({ height })}>{text}</button>{/each}</div></div>
    <label class="row"><span class="grow">하루 예산</span><select class="btn" value={budget} onchange={(e) => set({ budget: Number(e.currentTarget.value) })}>{#each s.budgets as b (b)}<option value={String(b)}>{b ? `$${b}` : "없음"}</option>{/each}</select></label>
  </div>
{/if}

<style>
  .spend { display: grid; gap: 8px; margin: 8px 0; } .card { display: grid; gap: 10px; margin: 0; padding: 18px 20px; } section.card { margin: 8px 0; } .card > b, .line b { font-size: 17px; font-weight: 700; } .card .btn { justify-self: start; min-width: 96px; min-height: 36px; border-radius: 18px; }
  .window button { grid-column: 1 / -1; justify-self: end; }
  .window { display: grid; grid-template-columns: 1fr auto; align-items: baseline; gap: 5px 10px; font-variant-numeric: tabular-nums; } .window strong { font-weight: 700; }
  .window i { grid-column: 1 / -1; height: 5px; border-radius: 3px; background: color-mix(in srgb, currentColor 16%, transparent); overflow: hidden; } .window i b { display: block; height: 100%; border-radius: 3px; background: currentColor; }
  details { padding: 4px 20px 8px; border-radius: var(--corner); background: var(--surface); } .more { display: grid; gap: 12px; padding: 8px 0; } summary { min-height: 34px; align-content: center; font-weight: 600; } .seg { justify-self: start; } .group { margin-top: 8px; }
  table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; } th { font-weight: 600; text-align: left; } td { text-align: right; } thead th { color: var(--dim); font-size: 12px; font-weight: 500; } thead th + th { text-align: right; } :is(th, td) { padding: 5px 0; } tfoot :is(th, td) { border-top: 1px solid var(--line); font-weight: 700; }
  small { display: block; color: var(--dim); font-size: 11.5px; font-weight: 500; line-height: 1.4; } .line { display: flex; align-items: center; gap: 10px; } .grow { flex: 1; }
</style>
