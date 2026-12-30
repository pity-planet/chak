<script lang="ts">
  import { onMount } from "svelte";
  import { call, subscribe, type Cycle } from "./lib/api";
  import { run } from "./look/cards";

  let { act, compact = false, dock = false }: {
    act: (work: () => Promise<string | void>) => Promise<void>;
    compact?: boolean;
    dock?: boolean;
  } = $props();
  let cycle = $state<Cycle | null>(null);
  let prefs = $state<Cycle["settings"]>({work:25,short:5,long:15,repeat:false});
  const fields = [["work","집중"],["short","쉬기"],["long","긴 쉬기"]] as const;
  let now = $state(Date.now());
  const running = $derived(!!cycle?.until);
  const seconds = $derived(cycle?.until ? Math.max(0,cycle.until-Math.floor(now/1000)) : cycle?.seconds ?? 1500);
  const change = (action:"toggle"|"skip"|"save") => act(async () => {
    now = Date.now();
    cycle = await call("pomodoro.control",action==="save" ? {action,settings:$state.snapshot(prefs)} : {action});
  });
  onMount(() => {
    const load = () => void call("pomodoro.control",{action:"view"}).then(v => {
      if (!cycle) prefs = {...v.settings};
      cycle = v;
    },()=>{});
    const sub = subscribe(({type,payload}) => {
      if (type==="pomodoro.changed") {
        const next = payload as Cycle;
        if (!cycle || JSON.stringify(cycle.settings) !== JSON.stringify(next.settings)) prefs = {...next.settings};
        cycle = next;
        now=Date.now();
      }
    }, load);
    void sub.then(load);
    const clock = setInterval(()=>{
      if (document.hidden || !cycle?.until) return;
      now = Date.now();
    },1000);
    return ()=>{clearInterval(clock);void sub.then(stop=>stop());};
  });
</script>
{#if cycle}
  <div class={["cycle",{compact,dock,rest:cycle.resting}]}>
    <div class="dial" style:--arc={Math.min(1,seconds/cycle.total)*360+"deg"}>
      <small>{cycle.resting ? "쉬기" : "집중"}</small>
      <b role="timer">{run(seconds)}</b>
    </div>
    {#if !dock}<span class="count" aria-label={`오늘 ${cycle.completed}번 집중 완료`}>오늘 {cycle.completed}번
      {#each Array(Math.min(cycle.completed, 24)) as _,i (i)}<i></i>{/each}
    </span>{/if}
    <div class="actions">
      <button type="button" class="btn strong" aria-label={running ? "뽀모도로 멈춤" : "뽀모도로 시작"} onclick={()=>change("toggle")}>{running ? "멈춤" : "시작"}</button>
      {#if !dock}<button type="button" class="btn" onclick={()=>change("skip")}>건너뛰기</button>{/if}
    </div>
  </div>
  {#if !compact && !dock}
    <form class="prefs" onsubmit={e=>{e.preventDefault();void change("save");}}>
      {#each fields as [key,label] (key)}
        <label>{label} <input type="number" min="1" max="180" required bind:value={prefs[key]} />분</label>
      {/each}
      <label>쉬는 시간 알림 반복 <input type="checkbox" bind:checked={prefs.repeat} /></label>
      <button type="submit" class="btn">저장</button>
    </form>
  {/if}
{/if}
<style>
  .cycle { --tone: #ee6354; display:grid; justify-items:center; gap:10px; font-family:Pretendard,system-ui,sans-serif; }
  .rest { --tone:#36ad83; }
  .dial { position:relative; display:grid; place-content:center; text-align:center; width:162px; aspect-ratio:1; }
  .dial::before { content:""; position:absolute; inset:0; border-radius:50%; background:conic-gradient(var(--tone) var(--arc), #85858930 0); mask:radial-gradient(closest-side, transparent 92%, black 93%); }
  b { font-size:38px; font-variant-numeric:tabular-nums; letter-spacing:-.045em; }
  small,.count { font-size:12px; color:var(--dim); }
  .count,.actions,.prefs,label { display:flex; align-items:center; gap:5px; flex-wrap:wrap; justify-content:center; }
  .count { max-width:200px }
  i { width:6px; height:6px; border-radius:50%; background:var(--tone); }
  .compact {gap:4px} .compact .dial {width:100px} .compact b {font-size:24px}
  .compact .btn,.dock .btn {font-size:12px; padding:4px 8px; border-radius:14px}
  .dock {display:flex; align-items:center; padding-inline:6px} .dock .dial {width:52px} .dock b {font-size:14px} .dock small {font-size:10px}
  .prefs {margin:14px auto; gap:12px; font-size:13px}
  input[type=number] {width:54px; border-radius:9px; padding:5px}
</style>
