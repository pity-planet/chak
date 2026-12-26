<script lang="ts">
  import { onMount } from "svelte";
  import { call, CommandError } from "../lib/api";
  /** What was written last is still there. */
  let text = $state(localStorage.getItem("calc.text") ?? "");
  let out = $state<{ value: string; unit: string | null } | null>(null);
  let problem = $state("");
  let turn = 0;
  let memory = $state(Number(localStorage.getItem("calc.memory") ?? 0) || 0);
  /** What is read out: once the writing pauses, not at every figure. */
  let said = $state("");
  $effect(() => { const now = out ? `${out.value} ${out.unit ?? ""}` : problem, later = setTimeout(() => (said = now), 800); return () => clearTimeout(later); });
  const value = $derived(out && !out.unit ? Number(out.value.replaceAll(",", "")) : null);
  const keep = (n: number) => { memory = Number(n.toPrecision(15)); localStorage.setItem("calc.memory", String(memory)); };
  function recall() { text += (/[\d)]$/.test(text.trim()) ? "+" : "") + (memory < 0 ? `(${memory})` : memory); void run(); }
  onMount(() => void run());
  async function run() {
    const mine = ++turn;
    localStorage.setItem("calc.text", text);
    if (!text.trim()) { out = null; problem = ""; return; }
    try {
      const r = await call("calc.run", { text });
      if (mine === turn) { out = r; problem = ""; localStorage.setItem("calc.last", `${r.value.replaceAll(",", "")}${r.unit ? ` ${r.unit}` : ""}`); }
    } catch (e) {
      if (mine === turn) { out = null; problem = e instanceof CommandError ? e.message : "계산하지 못했습니다."; }
    }
  }
</script>

<input type="text" data-first bind:value={text} oninput={run} onkeydown={(e) => { if (e.key === "Enter" && !e.isComposing && out) { text = out.value.replaceAll(",", ""); void run(); } }}
  placeholder="12*(3+4), 5000+10%, 32평 m2" aria-label="계산식 또는 단위 변환" spellcheck="false" autocomplete="off" />
<output aria-live="off">{#if out}<b>{out.value}</b>{out.unit ? ` ${out.unit}` : ""}{:else if problem}<span class="dim">{problem}</span>{/if}</output><span class="spoken" role="status">{said}</span>

<div class="memory"><button class="btn" type="button" disabled={value === null} onclick={() => keep(memory + (value ?? 0))} aria-label="메모리에 더하기">M+</button><button class="btn" type="button" disabled={value === null} onclick={() => keep(memory - (value ?? 0))} aria-label="메모리에서 빼기">M−</button><button class="btn" type="button" disabled={!memory} onclick={recall} aria-label="메모리 불러오기">MR</button><button class="btn" type="button" disabled={!memory} onclick={() => keep(0)} aria-label="메모리 삭제">MC</button><span>{memory ? memory.toLocaleString("ko-KR", { maximumFractionDigits: 10 }) : ""}</span></div>

<style>
  .memory { display: flex; align-items: center; gap: 6px; font-variant-numeric: tabular-nums; }
  output { display: block; min-height: 34px; overflow: hidden; font-size: 15px; text-overflow: ellipsis; user-select: text; -webkit-user-select: text; }
  output b { font-size: 24px; font-weight: 450; font-variant-numeric: tabular-nums; }
</style>
