<script lang="ts">
  /** One workflow being made: its name, what starts it, and the steps from top to bottom. */
  import { onMount, untrack } from "svelte";
  import { call, type Trigger, type Work } from "../lib/api";
  import { keyCaps, toAccelerator } from "../lib/keys";
  import Pick from "../lib/Pick.svelte";
  import Pix from "../look/Pix.svelte";
  import { DAYS } from "../today/alarms";
  import { ALL, clock, minutes, signOf, STARTS, type Draft, type Page } from "./shape";
  import Sign from "./Sign.svelte";

  let { page: s, draft, act, onsave, oncancel }: { page: Page; draft: Draft; act: (work: () => Promise<unknown>, done?: string) => Promise<void>; onsave: (d: Draft) => void; oncancel: () => void } = $props();
  let d = $state(untrack(() => $state.snapshot(draft) as Draft));
  let adding = $state(untrack(() => !draft.steps.length));
  let listening = $state(false);
  /** What can be chosen by name. The lists that are looked up come a moment later. */
  let found = $state<Record<string, [string, string][]> | null>(null);
  onMount(() => void Promise.all([
    call("apps.list", {}).then((l) => l.map((a): [string, string] => [a.id, a.name]), () => []),
    call("projects.list", {}).then((p) => p.projects.map((x): [string, string] => [x.id, x.name]), () => []),
    call("flow.rules", {}).then((l) => l.map((r): [string, string] => [r.rule.id, r.rule.name]), () => []),
  ]).then(([app, project, rule]) => (found = { app, project, rule })));
  const looked = (kind: string) => kind === "app" || kind === "project" || kind === "rule";

  const STARTING = [["manual", "직접 실행"], ["daily", "시간"], ["hotkey", "단축키"], ["folder", "새 파일"], ["timer_done", "타이머 종료"], ["agent_waiting", "AI 답변 대기"], ["app", "앱 전환"]] as const;
  function start(kind: Trigger["kind"]) {
    if (kind === d.trigger.kind) return;
    listening = false;
    d.trigger = kind === "hotkey" ? { kind, keys: "" } : kind === "daily" ? { kind, hour: 9, minute: 0, weekdays: [...ALL] } : kind === "folder" ? { kind, folder: "" } : kind === "app" ? { kind, id: "" } : { kind };
  }
  /** Steps that are no command: waiting, conditions, programs and the AI. */
  const MORE = $derived<[string, string, Work][]>([
    ...(s.scripts[0] ? [["script", "프로그램 실행", { kind: "script", id: s.scripts[0].id }] as [string, string, Work]] : []),
    ["ai", "AI에게 시키기", { kind: "ai", instruction: "핵심을 다섯 줄로 요약해 줘", file: "", outside: false }], ["wait", "기다리기", { kind: "wait", seconds: 5 }],
    ["if_time", "시간 조건", { kind: "if_time", from: 540, to: 1080 }], ["if_weekday", "요일 조건", { kind: "if_weekday", weekdays: [true, true, true, true, true, false, false] }], ["if_app", "앱 조건", { kind: "if_app", id: "", running: true }],
  ]);
  const add = (w: Work) => { d.steps = [...d.steps, $state.snapshot(w) as Work]; adding = false; };
  const usual = (kind: string) => (kind === "percent" ? 30 : kind === "minutes" ? 10 : (s.choices[kind]?.[0]?.[0] ?? ""));
  const move = (i: number, by: number) => { const l = [...d.steps]; l.splice(i + by, 0, ...l.splice(i, 1)); d.steps = l; };

  /** Pressed instead of typed. Every key but Escape will do, together with one of the three that make a shortcut. */
  function onkey(e: KeyboardEvent) {
    if (!listening || e.isComposing || /^(Control|Alt|Shift|Meta|OS|CapsLock|Fn)/.test(e.code)) return;
    e.preventDefault(); e.stopPropagation();
    if (e.key === "Escape") { listening = false; return; }
    if (!e.altKey && !e.ctrlKey && !e.metaKey) return void act(async () => { throw new Error(`${keyCaps("Control+Alt+Super", s.os).join(" ")} 중 하나와 함께 누르세요.`); });
    const { altKey, ctrlKey, metaKey, shiftKey, code } = e;
    // Keys without a name of their own in keys.ts go by the name the browser has for them; the host knows it, too.
    const keys = toAccelerator(e) ?? toAccelerator({ altKey, ctrlKey, metaKey, shiftKey, code: "KeyA" })?.replace(/A$/, code);
    if (keys && d.trigger.kind === "hotkey") d.trigger.keys = keys;
    listening = false;
  }
</script>

<svelte:window onkeydowncapture={onkey} />

{#snippet week(list: boolean[], set: (l: boolean[]) => void)}
  <span class="weekdays" role="group" aria-label="요일">{#each DAYS as day, i (day)}<button type="button" aria-pressed={list[i]} onclick={() => set(list.map((x, k) => (k === i ? !x : x)))}>{day}</button>{/each}</span>
{/snippet}
{#snippet from(kind: string, value: string | number, label: string, set: (v: string) => void)}
  {const list = $derived(found?.[kind] ?? s.choices[kind] ?? [])}
  <select class="btn" {value} aria-label={label} onchange={(e) => set(e.currentTarget.value)}>
    {#if looked(kind)}<option value="">선택…</option>{#if value && !list.some(([id]) => id === value)}<option {value}>{found ? "알 수 없음" : "…"}</option>{/if}{/if}
    {#each list as [id, name] (id)}<option value={id}>{name}</option>{/each}
  </select>
{/snippet}

<div class="group pad">
  <input type="text" bind:value={d.name} maxlength="80" placeholder="이름" aria-label="이름" {@attach (n) => n.focus()} />
  <Pick label="실행 시점" value={d.trigger.kind} options={STARTING} onpick={start}>{#snippet picture(kind)}<Pix name={STARTS[kind]} size={22} />{/snippet}</Pick>
  {#if d.trigger.kind === "hotkey"}
    <div class="line"><button class={["btn", { strong: listening }]} type="button" onclick={() => (listening = !listening)}>{#if listening}<span role="status">키를 누르세요</span>{:else if d.trigger.keys}{#each keyCaps(d.trigger.keys, s.os) as k, i (i)}<kbd>{k}</kbd>{/each}{:else}<Pix name="plus" size={11} />단축키 추가{/if}</button></div>
  {:else if d.trigger.kind === "daily"}{const t = $derived(d.trigger)}
    <div class="line">{@render week(t.weekdays, (l) => (t.weekdays = l))}<input type="time" aria-label="시간" value={clock(t.hour * 60 + t.minute)} onchange={(e) => { const m = minutes(e.currentTarget.value); t.hour = Math.floor(m / 60); t.minute = m % 60; }} /></div>
  {:else if d.trigger.kind === "folder"}{const t = $derived(d.trigger)}
    <div class="line"><button class="btn" type="button" onclick={() => act(async () => { const f = await call("flow.pick_folder", {}); if (f) t.folder = f.path; })}><Pix name="stack" size={13} />{t.folder.split(/[\\/]/).at(-1) || "폴더 선택…"}</button></div>
  {:else if d.trigger.kind === "app"}{const t = $derived(d.trigger)}
    <div class="line">{@render from("app", t.id, "앱", (v) => (t.id = v))}</div>
  {/if}

  {#each d.steps as w, i (i)}
    <div class="step"><Sign work={w} />
      {#if w.kind === "do"}{const a = $derived(s.actions.find((x) => x.id === w.action))}
        <span class="what">{a?.label ?? "알 수 없는 작업"}</span>
        {#each a?.inputs ?? [] as [name, label, kind] (name)}
          {#if looked(kind) || s.choices[kind]}{@render from(kind, w.args[name] ?? "", label, (v) => (w.args[name] = v))}
          {:else if kind === "percent"}<input type="range" min="0" max="100" bind:value={w.args[name]} aria-label={label} /><span class="dim">{w.args[name]}%</span>
          {:else if kind === "minutes"}<input type="number" min="1" max="1440" bind:value={w.args[name]} aria-label={label} /><span class="dim">분</span>
          {:else}<input type="text" bind:value={w.args[name]} placeholder={label} aria-label={label} onchange={() => { const v = String(w.args[name] ?? "").trim(); if (kind === "link" && v && !v.includes("://")) w.args[name] = `https://${v}`; }} />{/if}
        {/each}
      {:else if w.kind === "wait"}<span class="what">기다리기</span><input type="number" min="1" max="600" bind:value={w.seconds} aria-label="초" /><span class="dim">초</span>
      {:else if w.kind === "if_time"}<span class="what">이 시간에만 계속</span><input type="time" aria-label="부터" value={clock(w.from)} onchange={(e) => (w.from = minutes(e.currentTarget.value))} />~<input type="time" aria-label="까지" value={clock(w.to)} onchange={(e) => (w.to = minutes(e.currentTarget.value))} />
      {:else if w.kind === "if_weekday"}<span class="what">이 요일에만 계속</span>{@render week(w.weekdays, (l) => (w.weekdays = l))}
      {:else if w.kind === "if_app"}{@render from("app", w.id, "앱", (v) => (w.id = v))}<select class="btn" value={String(w.running)} onchange={(e) => (w.running = e.currentTarget.value === "true")} aria-label="상태"><option value="true">열려 있을 때만 계속</option><option value="false">닫혀 있을 때만 계속</option></select>
      {:else if w.kind === "ai"}<span class="what">AI에게</span><input type="text" bind:value={w.instruction} maxlength="500" aria-label="AI에게 시킬 일" /><button class="btn" type="button" onclick={() => act(async () => { const f = await call("flow.pick_file", {}); if (f) w.file = f.path; })}><Pix name="notes" size={13} />{w.file.split(/[\\/]/).at(-1) || "읽을 문서 선택…"}</button><label class="line"><input type="checkbox" bind:checked={w.outside} />인터넷으로 보내기 허용 (개인정보는 가리고, 요금이 나옵니다)</label>
      {:else if w.kind === "script"}<span class="what">프로그램 실행</span><select class="btn" bind:value={w.id} aria-label="프로그램">{#each s.scripts as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>{/if}
      <span class="grow"></span><button class="x" type="button" aria-label={`${i + 1}단계 위로`} disabled={i === 0} onclick={() => move(i, -1)}><Pix name="up" size={10} /></button><button class="x" type="button" aria-label={`${i + 1}단계 아래로`} disabled={i === d.steps.length - 1} onclick={() => move(i, 1)}><Pix name="down" size={10} /></button><button class="x" type="button" aria-label={`${i + 1}단계 삭제`} onclick={() => (d.steps = d.steps.filter((_, k) => k !== i))}><Pix name="close" size={9} /></button></div>
  {/each}
  {#if adding}
    <div class="line kinds" role="group" aria-label="추가할 작업">
      {#each s.actions as a (a.id)}<button class="btn" type="button" onclick={() => add({ kind: "do", action: a.id, args: Object.fromEntries(a.inputs.map(([n, , k]) => [n, usual(k)])) })}><Pix name={signOf(a.id)} size={13} />{a.label}</button>{/each}
      {#each MORE as [id, name, w] (id)}<button class="btn" type="button" onclick={() => add(w)}><Pix name={signOf(id)} size={13} />{name}</button>{/each}
    </div>
  {/if}
  <div class="line">{#if !adding}<button class="btn" type="button" aria-label="작업 추가" onclick={() => (adding = true)}><Pix name="plus" size={11} />작업 추가</button>{/if}
    <span class="grow"></span><button class="btn" type="button" data-esc onclick={oncancel}>취소</button><button class="btn strong" type="button" disabled={!d.name.trim() || !d.steps.length} onclick={() => onsave($state.snapshot(d) as Draft)}>저장</button></div>
</div>

<style>
  .pad { display: grid; gap: 12px; margin-bottom: 14px; padding: 14px; }
  .line, .step { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .step { min-height: 44px; padding: 6px 6px 6px 12px; border-radius: 22px; background: var(--entry); }
  .kinds { gap: 6px; }
  .grow { flex: 1; }
  .what { margin-right: 4px; }
  input[type="text"] { flex: 1; min-width: 120px; }
  input[type="number"] { width: 74px; }
  .weekdays { width: 252px; }
  kbd { font: inherit; }
</style>
