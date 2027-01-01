<script lang="ts">
  /** The ring under the pointer, for a file, for text, or with what the person picked. */
  import { onMount } from "svelte";
  import { call, subscribe, type RingView } from "./lib/api";
  import { deedOf, type Own } from "./look/corners";
  import { flow } from "./look/light.svelte";
  import Pix from "./look/Pix.svelte";
  import Ring, { sliceAt, type Slice } from "./look/Ring.svelte";

  import Give from "./Give.svelte";
  const MAC = navigator.userAgent.includes("Mac");
  let giving = $state(false);
  const FILES: Slice[] = [
    { id: "airdrop", label: MAC ? "AirDrop" : "에어드롭으로 보내기", pic: "air" },
    { id: "convert", label: "변환", pic: "drop" },
    { id: "zip", label: "ZIP", pic: "stack" },
    { id: "keep", label: "Dock에 담기", pic: "dock" },
    { id: "store", label: "보관함", pic: "layouts" },
    { id: "paths", label: "경로 복사", pic: "copy" },
    { id: "names", label: "이름 복사", pic: "letter" },
    ...(!MAC ? [{ id: "share", label: "공유", pic: "out" } satisfies Slice] : []),
    { id: "menu", label: "원래 메뉴", pic: "list" },
  ];
  const TEXT: Slice[] = [
    { id: "copy", label: "복사", pic: "copy" },
    { id: "plain", label: "한 줄로 복사", pic: "minus" },
    { id: "note", label: "메모에 저장", pic: "notes" },
    { id: "count", label: "글자 수", pic: "letter" },
    { id: "menu", label: "원래 메뉴", pic: "list" },
  ];
  const NEEDS: Record<string, "file" | "atlas" | "focus"> = { convert: "file", zip: "file", store: "atlas", note: "focus" };

  let v = $state<RingView | null>(null);
  /** Choosing which computer the files go to. */
  let which = $state(false);
  let own = $state<Own>({ apps: [], workflows: [], projects: [] });
  let aim = $state(-1);
  let notice = $state("");
  const kind = $derived(v?.about.kind ?? "none");
  const slices = $derived.by((): Slice[] => {
    if (!v) return [];
    const peers = v.peers.filter((p) => p.linked);
    if (which) return [...peers.map((p): Slice => ({ id: p.id, label: p.name, pic: "home" })), { id: "back", label: "뒤로", pic: "left" }];
    if (kind !== "none") {
      const send: Slice = MAC && !peers.length
        ? { id: "send", label: "다른 기기로 보내기", pic: "out" }
        : { id: "send", label: peers.length === 1 ? (peers[0]?.name ?? "") : "내 기기", pic: "out", off: peers.length ? undefined : "켜져 있는 기기가 없습니다" };
      const files = MAC || v.peers.length ? [send, ...FILES] : FILES;
      return (kind === "files" ? files : TEXT).map(s => {
        const n = NEEDS[s.id];
        return n && v?.off[n] ? { ...s, off: "설정에서 꺼져 있습니다" } : s;
      });
    }
    return v.prefs.items.map((id, i): Slice => { const d = deedOf(id, own); return { id: `${i}`, label: d.name, pic: d.pic, app: d.app, off: id === "none" ? "비어 있음" : undefined }; });
  });
  function take(next: RingView) {
    giving = false; v = next; aim = -1; notice = ""; which = false;
    flow(0, 1);
    // Names of what the person made themselves; a part that is switched off has none.
    if (next.prefs.items.some((i) => i.startsWith("app:"))) void call("apps.list", {}).then((a) => (own.apps = a), () => {});
    if (next.prefs.items.some((i) => i.startsWith("workflow:"))) void call("workflow.list", {}).then((w) => (own.workflows = w.workflows.map((x) => ({ id: x.workflow.id, name: x.workflow.name }))), () => {});
    if (next.prefs.items.some((i) => i.startsWith("project:"))) void call("projects.list", {}).then((p) => (own.projects = p.projects), () => {});
  }
  const close = () => void call("slide.hide", {}).catch(() => {});
  async function pick(i: number) {
    const s = slices[i];
    if (!s || s.off || giving) return;
    if (!MAC && !which && s.id === "airdrop") { giving = true; return; }
    if (which && s.id === "back") { which = false; aim = -1; return; }
    const peers = v?.peers.filter((p) => p.linked) ?? [];
    if (!which && s.id === "send" && peers.length > 1) { which = true; aim = -1; return; }
    try { await call("ring.run", kind === "none" ? { slice: v?.prefs.items[i] ?? "none", deed: null } : { slice: null, deed: which ? "send" : s.id, ...(which ? { to: s.id } : s.id === "send" && peers[0] ? { to: peers[0].id } : {}) }); } catch (e) { notice = e instanceof Error ? e.message : "실행하지 못했습니다."; }
  }
  onMount(() => {
    void call("ring.get", {}).then(take, () => {});
    const stop = subscribe(({ type, payload }) => {
      if (type === "ring.opened") take(payload as RingView);
      else if (type === "slide.visibility" && !(payload as { visible: boolean }).visible) giving = false;
      else if (type === "ring.aim" && !giving) {
        // The button is still held: the direction picks, and letting go does it.
        const p = payload as { x: number; y: number; up: boolean };
        aim = sliceAt(p.x, p.y, slices.length, 40);
        if (p.up && aim >= 0) void pick(aim);
      }
    }, () => void call("ring.get", {}).then(take, () => {}));
    return () => void stop.then((f) => f());
  });
  const middle = $derived(slices[aim]?.label ?? (kind === "files" ? (v?.about.count === 1 ? (v.about.name ?? "") : `${v?.about.count}개`) : kind === "text" ? `${v?.about.count}자` : ""));
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); close(); } }} />

{#if giving}
  <Give folder={!!v?.about.folder} {close} />
{:else if v}
  <Ring {slices} bind:aim hue={kind === "files" ? "teal" : kind === "text" ? "violet" : "sky"} name={kind === "files" ? "파일로 할 일" : kind === "text" ? "글로 할 일" : "링 메뉴"} onpick={(i) => void pick(i)}>
    {#snippet core()}<button type="button" aria-label="닫기" onclick={close}>{#if notice}<small class="said" role="status">{notice}</small>{:else if middle}<b class={{ small: middle.length > 9 }}>{middle}</b>{:else}<Pix name="close" size={14} />{/if}</button>{/snippet}
  </Ring>
{/if}

<style>
  .small { display: -webkit-box; overflow: hidden; font-size: 13px; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; word-break: break-all; }
  .said { white-space: normal; }
</style>
