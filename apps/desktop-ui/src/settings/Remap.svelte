<script lang="ts">
  import { onDestroy } from "svelte";
  import { call, type KeyChange, type KeyPair, type SpecialKeys } from "../lib/api";
  import Switch from "../lib/Switch.svelte";
  import type { Act } from "./index";

  let { special = $bindable(), act }: { special: SpecialKeys; act: Act } = $props();
  const common: KeyPair[] = [[58, 114], [512, 56]];
  const names = new Map<number, string>([
    [0x138, "오른쪽 Alt"], [0x11d, "오른쪽 Ctrl"], [114, "한/영"], [113, "한자"],
    [512, "Copilot"], [58, "Caps Lock"], [0x15d, "Menu"], [0x152, "Insert"],
    [56, "왼쪽 Alt"], [29, "왼쪽 Ctrl"], [42, "왼쪽 Shift"], [54, "오른쪽 Shift"],
    [0x15b, "왼쪽 Windows"], [0x15c, "오른쪽 Windows"], [1, "Esc"], [14, "Backspace"],
    [15, "Tab"], [28, "Enter"], [57, "Space"], [0x153, "Delete"], [0x147, "Home"], [0x14f, "End"],
    [0x149, "Page Up"], [0x151, "Page Down"], [0x148, "↑"], [0x150, "↓"], [0x14b, "←"], [0x14d, "→"],
  ]);
  for (const [start, row] of [[2, "1234567890-="], [16, "QWERTYUIOP[]"], [30, "ASDFGHJKL;’"], [44, "ZXCVBNM,./"]] as const) {
    [...row].forEach((name, i) => names.set(start + i, name));
  }
  for (let i = 0; i < 12; i++) names.set(i < 10 ? 59 + i : 77 + i, `F${i + 1}`);
  for (const [n, label] of [[41, "`"], [43, "\\"], [0x11c, "숫자판 Enter"], [0x135, "숫자판 /"], [0x137, "Print Screen"], [69, "Num Lock"], [70, "Scroll Lock"]] as const) names.set(n, label);
  [..."789-456+1230."].forEach((key, i) => names.set(71 + i, "숫자판 " + key));
  const nameOf = (n: number) => names.get(n) ?? `스캔 코드 ${n.toString(16).toUpperCase()}`;
  const describe = ([a, b]: KeyPair) => `${nameOf(a)} → ${nameOf(b)}`;
  let from = $state(0);
  let waiting = $state(false);
  let pending = $state<KeyPair | null>(null);
  let trial = $state(0);
  let seconds = $state(0);
  let message = $state("");
  let timer: ReturnType<typeof setTimeout>;
  let generation = 0;
  const change = (change: KeyChange) => call("keys.set_special", { change });

  function reset() {
    generation++;
    clearTimeout(timer);
    waiting = false;
    from = trial = 0;
    pending = null;
    message = "";
  }
  function finish(action: KeyChange) {
    reset();
    void act(async () => {
      const k = await change(action);
      if (k && typeof k === "object") special = k;
    });
  }
  function cancel() {
    reset();
    void change("cancel").catch(() => {});
  }
  onDestroy(() => { if (waiting || pending) cancel(); });

  async function tryPair(pair: KeyPair) {
    reset();
    pending = pair;
    const turn = generation;
    seconds = 10;
    const end = Date.now() + 10000;
    try {
      const id = await change({ add: pair });
      if (generation !== turn || typeof id !== "number") return;
      trial = id;
      function tick() {
        seconds = Math.ceil((end - Date.now()) / 1000);
        if (seconds <= 0) {
          cancel();
          message = "원래대로 돌아갔습니다.";
        } else timer = setTimeout(tick, 200);
      }
      tick();
    } catch (err) {
      cancel();
      message = err instanceof Error ? err.message : "키를 바꾸지 못했습니다.";
    }
  }

  async function capture(source = 0) {
    reset();
    from = source;
    waiting = true;
    const turn = generation;
    const end = Date.now() + 15000;
    async function poll() {
      if (turn !== generation) return;
      try {
        const k = await call("keys.special", { poll: true });
        if (turn !== generation) return;
        if (typeof k === "number") {
          if (source) await tryPair([source, k]);
          else if (special.pairs.some(([a]) => a === k) || (k === 58 && special.hangul) || (k === 512 && special.alt)) {
            cancel();
            message = "이미 바꾼 키입니다. 기존 바꾸기를 먼저 끄거나 삭제하세요.";
          } else await capture(k);
        } else if (Date.now() >= end) cancel();
        else timer = setTimeout(poll, 80);
      } catch { cancel(); message = "키를 읽지 못했습니다."; }
    }
    try {
      await change("capture");
      await poll();
    } catch (err) {
      reset();
      message = err instanceof Error ? err.message : "키를 받을 수 없습니다.";
    }
  }
</script>

<svelte:window onblur={() => { if (waiting) cancel(); }} />
<div class="row">
  <strong class="grow">키 바꾸기</strong>
  <button type="button" class="btn" onclick={() => finish("off")}>모두 끄기</button>
  <button type="button" class="btn" disabled={waiting || !!pending} onclick={() => capture()}>추가</button>
</div>
<span class="why">관리자 권한으로 실행한 앱에서는 동작하지 않을 수 있습니다. 키를 누른 기록은 저장하지 않습니다.</span>
<div role="status">
  {#if waiting}
    <div class="row">
      <span class="grow">{from ? nameOf(from) + " 대신 쓸 키를 누르거나 고르세요." : "바꿀 키를 누르세요."}</span>
      {#if from}
        <select class="btn" aria-label="대신할 키" onchange={(e) => tryPair([from, Number(e.currentTarget.value)])}>
          <option value="" disabled selected>목록에서 선택</option>
          {#each [...names] as [n, label] (n)}<option value={n}>{label}</option>{/each}
        </select>
      {/if}
      <button type="button" class="btn" onclick={cancel}>취소</button>
    </div>
  {:else if pending}
    <div class="row">
      <span class="grow">{describe(pending)} · {seconds}초 뒤 되돌립니다.</span>
      <button type="button" class="btn" onclick={cancel}>되돌리기</button>
      <button type="button" class="btn" disabled={!trial} onclick={() => finish({ keep: trial })}>유지</button>
    </div>
  {:else if message}{message}{/if}
</div>
{#each special.pairs as pair (pair[0])}
  <div class="row">
    <span class="grow">{describe(pair)}</span>
    <button type="button" class="btn" disabled={waiting || !!pending} aria-label={describe(pair) + " 삭제"} onclick={() => finish({ remove: pair[0] })}>삭제</button>
  </div>
{/each}
<small>자주 쓰는 바꾸기</small>
{#each common as pair (pair[0])}
  <div class="row">
    <span class="grow">{describe(pair)}
      {#if pair[0] === 58}<span class="why">대문자 고정은 Shift+Caps Lock으로 켜고 끕니다.</span>{/if}
    </span>
    <Switch disabled={waiting || !!pending} checked={pair[0] === 58 ? special.hangul : special.alt} label={describe(pair)}
      onchange={(on) => on ? tryPair(pair) : finish({ remove: pair[0] })} />
  </div>
{/each}

<style>
  .row { gap: 8px; flex-wrap: wrap; }
  small { display: block; margin-top: 12px; }
</style>
