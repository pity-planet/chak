<script lang="ts">
  /** Projects: what belongs to a piece of work, and opening it all again. */
  import Pix from "./look/Pix.svelte";
  import Blank from "./look/Blank.svelte";
  import { light as lit } from "./look/light.svelte";
  import { onMount, tick } from "svelte";
  import { call, subscribe, type TabReview, type AppInfo, type Following, type Merge, type PlanStep, type Project, type ProjectRef, type RestoreReport, type Suggestion, type WindowInfo } from "./lib/api";
  import AppIcon from "./lib/AppIcon.svelte";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";

  let { act }: { act: (work: () => Promise<string | void>) => Promise<void> } = $props();
  let os = $state("");
  let list = $state<Project[]>([]);
  let off = $state(false);
  let archived = $state(false);
  /** The one being edited; an empty id marks a new one. */
  let edit = $state<Project | null>(null);
  let plan = $state<{ project: Project; steps: PlanStep[]; windows: number } | null>(null);
  let chosen = $state<number[]>([]);
  let places = $state(true);
  let report = $state<RestoreReport | null>(null);
  let offers = $state<{ id: string; name: string; merge: Merge }[]>([]);
  let taking = $state<string[]>([]);
  let suggestions = $state<Suggestion[]>([]);
  let apps = $state<AppInfo[]>([]);
  let link = $state("");
  let removed = $state<string | null>(null);
  let busy = $state(false);
  let follow = $state<Following | null>(null);
  let tag = $state("");
  let only = $state("");
  /** Choosing whose windows a snapshot keeps. */
  let snapshotReason = $state<string | null>(null);
  let review = $state<TabReview | null>(null);
  let includeTabs = $state(false);
  let approved = $state<number[]>([]);
  let heading = $state<HTMLElement>();
  let trigger: HTMLElement;
  const snapshot = (cancel = false) => act(async () => {
    if (!picking || busy) return;
    busy = true;
    try {
      const result = review
        ? await call("projects.approve", { token: review.token, chosen: cancel ? null : approved })
        : cancel ? null : await call("projects.snapshot", { id: picking.project.id, apps: picking.apps, tabs: includeTabs });
      if (result && "token" in result) {
        review = result;
        approved = result.tabs.map((_, i) => i);
        await tick();
        heading?.focus();
        return;
      }
      picking = null;
      review = null;
      await tick();
      trigger?.focus();
      if (result) {
        await load();
        return `창 ${result.windowCount}개를 저장했습니다.`;
      }
    } catch (error) {
      review = null;
      await tick();
      heading?.focus();
      throw error;
    } finally { busy = false; }
  });
  let picking = $state<{ project: Project; windows: WindowInfo[]; apps: string[] } | null>(null);
  let other = $state<number | null>(null);
  const OTHER = $derived(os === "macOS" ? "Windows" : "macOS");
  const tags = $derived([...new Set(list.flatMap((p) => p.tags ?? []))].sort());
  /** Dark ink on light colours. */
  const addTag = () => { const t = tag.trim(); if (edit && t && !(edit.tags ?? []).includes(t)) edit.tags = [...(edit.tags ?? []), t]; tag = ""; };
  /** Gives a missing item another target on this computer, for good. */
  const relink = (index: number, target: string) => act(async () => {
    if (!plan) return;
    const refs = plan.project.refs.map((r, i) => (i === index ? { ...r, targets: { ...r.targets, [os]: target } } : r));
    const p = await save({ ...plan.project, refs });
    await load();
    await ask(p);
  });
  const relinkFile = (index: number, folder: boolean) => act(async () => { const target = (await call("projects.pick", { folder }))[0]?.targets[os]; if (target) await relink(index, target); });

  const load = async () => {
    try {
      ({ os, snapshotReason, projects: list } = await call("projects.list", {}));
      suggestions = await call("projects.suggest", {});
      follow = await call("projects.follow", { on: null });
      off = false;
    } catch { off = true; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => {
      if (type === "projects.changed" || type === "context.switched" || type === "modules.changed" || (type === "slide.visibility" && (payload as { visible: boolean }).visible)) void load();
    }, () => void load());
    return () => void stop.then((f) => f());
  });

  const COLORS = [["#c8ec74", "연두"], ["#ffb14a", "주황"], ["#ff8f8f", "분홍"], ["#7cc4ff", "하늘"], ["#c79bff", "보라"], ["#9aa0a8", "회색"]] as const;
  const KIND = { app: "앱", file: "파일", folder: "폴더", link: "링크" } as const;
  const blank = (): Project => ({ id: "", name: "", color: "#c8ec74", note: "", archived: false, refs: [], snapshotAt: null, windowCount: 0, tags: [], preferred: false, autoSave: false });
  const save = (p: Project) => call("projects.save", { id: p.id || null, name: p.name, color: p.color, note: p.note, archived: p.archived, refs: p.refs, tags: p.tags ?? [], preferred: p.preferred ?? false, autoSave: p.autoSave ?? false });
  const add = (r: ProjectRef) => { if (edit && !edit.refs.some((x) => x.kind === r.kind && JSON.stringify(x.targets) === JSON.stringify(r.targets))) edit.refs = [...edit.refs, r]; };
  const pick = (folder: boolean) => act(async () => { for (const r of await call("projects.pick", { folder })) add(r); });
  function addLink() {
    const url = /^https?:\/\//.test(link.trim()) ? link.trim() : `https://${link.trim()}`;
    try { add({ kind: "link", label: new URL(url).host, targets: { any: url } }); link = ""; } catch { void act(async () => { throw new Error("주소가 올바르지 않습니다."); }); }
  }
  const start = (p: Project | null) => { edit = p ? { ...p, refs: [...p.refs] } : blank(); if (!apps.length) void act(async () => { apps = await call("apps.list", {}); }); };

  const ask = (p: Project) => act(async () => {
    const r = await call("projects.plan", { id: p.id });
    plan = { project: p, ...r };
    if (!apps.length && r.steps.some((s) => s.kind === "app" && s.state !== "ready" && s.state !== "open")) apps = await call("apps.list", {});
    chosen = r.steps.filter((s) => !(snapshotReason && p.refs[s.index]?.snapshotApp) && (s.state === "ready" || s.state === "open")).map((s) => s.index);
    places = r.windows > 0;
    report = null;
  });
  const restore = () => act(async () => {
    if (!plan) return;
    busy = true;
    try { report = await call("projects.restore", { id: plan.project.id, chosen, windows: places }); plan = null; } finally { busy = false; }
  });
  const stateText = { ready: ["열 수 있음", "good"], open: ["이미 열림", "good"], missing: ["이 컴퓨터에 없음", "bad"], needs_mapping: ["위치 지정 필요", "wait"] } as const;
  const outcomeText = { opened: ["열림", "good"], already_open: ["이미 열려 있음", "good"], skipped: ["건너뜀", "off"], missing: ["찾을 수 없음", "bad"], needs_mapping: ["위치 지정 필요", "wait"], failed: ["열지 못함", "bad"] } as const;
  const placeText = { done: "완료", partial: "일부만 맞춤", refused: "이 앱은 옮길 수 없음", app_not_running: "창이 없음", window_missing: "창이 없음", failed: "실패" } as const;
  const mergeText = { new: "새 프로젝트", same: "이미 같은 내용입니다", update: "가져올 파일이 더 최신입니다", older: "이 컴퓨터의 내용이 더 최신입니다", conflict: "양쪽 내용이 모두 바뀌었습니다. 가져오면 이 컴퓨터의 내용을 덮어씁니다" } as const;
  const shown = $derived(list.filter((p) => p.archived === archived && (!only || p.tags?.includes(only))).sort((a, b) => Number(b.preferred ?? false) - Number(a.preferred ?? false)));
</script>

{#if off}
  <Blank pic="layouts" name="프로젝트" hue="teal" why="함께 쓰는 앱, 파일, 창 배치를 저장해 두고 한 번에 엽니다." label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "context", enabled: true }); await load(); })} />
{:else if edit}
  <section class="group pad">
    <!-- svelte-ignore a11y_autofocus -->
    <input type="text" bind:value={edit.name} maxlength="80" placeholder="이름" aria-label="프로젝트 이름" autofocus />
    <div class="line" role="radiogroup" aria-label="색">{#each COLORS as [c, name] (c)}<button class="dot" type="button" role="radio" aria-label={name} title={name} aria-checked={edit.color === c} style:background={c} onclick={() => { if (edit) edit.color = c; }}></button>{/each}</div>
    <div class="line wrap">{#each edit.tags ?? [] as t (t)}<button class="btn" type="button" aria-label={`${t} 태그 삭제`} onclick={() => { if (edit) edit.tags = (edit.tags ?? []).filter((x) => x !== t); }}>#{t} <Pix name="close" size={9} /></button>{/each}<form class="line grow" onsubmit={(e) => { e.preventDefault(); addTag(); }}><input type="text" bind:value={tag} maxlength="24" placeholder="태그" aria-label="태그" /><button class="btn" type="submit" disabled={!tag.trim()}>추가</button></form></div>
    <textarea bind:value={edit.note} maxlength="5000" placeholder="메모" aria-label="메모"></textarea>
    <div class="line"><span class="grow">맨 앞에 고정</span><Switch checked={edit.preferred ?? false} label="맨 앞에 고정" onchange={(v) => { if (edit) edit.preferred = v; }} /></div>
    <div class="line"><span class="grow">창 배치 자동 저장</span><Switch checked={edit.autoSave ?? false} label="창 배치 자동 저장" onchange={(v) => { if (edit) edit.autoSave = v; }} /></div>
    {#each edit.refs as r, i (i)}
      <div class="line"><small>{r.snapshotApp ? "저장한 창 · " : ""}{KIND[r.kind]}</small><span class="grow">{r.label}</span>{#if !(r.targets[r.kind === "link" ? "any" : os])}<State tone="wait" text="위치 지정 필요" />{/if}{#if r.kind !== "link"}<button class="btn" type="button" aria-expanded={other === i} onclick={() => (other = other === i ? null : i)}>{OTHER}{r.targets[OTHER] ? " ✓" : ""}</button>{/if}<button class="x" type="button" aria-label={`${r.label} 제거`} onclick={() => { if (edit) edit.refs = edit.refs.filter((_, n) => n !== i); }}><Pix name="close" size={9} /></button></div>
      {#if other === i && r.kind !== "link"}<input type="text" value={r.targets[OTHER] ?? ""} placeholder={r.kind === "app" ? `${OTHER}에서 사용할 앱의 ID` : `${OTHER}에서의 경로`} aria-label={`${r.label}의 ${OTHER} 정보`} onchange={(e) => { const v = e.currentTarget.value.trim(); if (!edit) return; edit.refs = edit.refs.map((x, n) => { if (n !== i) return x; const targets = { ...x.targets }; if (v) targets[OTHER] = v; else delete targets[OTHER]; return { ...x, targets }; }); }} />{/if}
    {/each}
    <div class="line wrap">
      <select class="btn" aria-label="앱 추가" value="" onchange={(e) => { const a = apps.find((x) => x.id === e.currentTarget.value); e.currentTarget.value = ""; if (a) add({ kind: "app", label: a.name, targets: { [os]: a.id } }); }}><option value="">앱 추가</option>{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select>
      <button class="btn" type="button" onclick={() => pick(false)}>파일 추가</button><button class="btn" type="button" onclick={() => pick(true)}>폴더 추가</button>
    </div>
    <form class="line" onsubmit={(e) => { e.preventDefault(); addLink(); }}><input type="text" bind:value={link} placeholder="링크 주소" aria-label="링크 주소" /><button class="btn" type="submit" disabled={!link.trim()}>추가</button></form>
    <div class="line"><button class="btn" type="button" data-esc onclick={() => (edit = null)}>취소</button><button class="btn strong" type="button" disabled={!edit.name.trim()} onclick={() => act(async () => { if (edit) await save(edit); edit = null; await load(); })}>저장</button></div>
  </section>
{:else if plan}
  <section class="group pad">
    <b>“{plan.project.name}” 열기</b>
    {#each plan.steps as s (s.index)}
      {#if snapshotReason && plan.project.refs[s.index]?.snapshotApp}
        <p class="dim">{s.label} · {snapshotReason}</p>
      {:else}
        {@render step(s)}
      {/if}
    {:else}<p class="dim">저장된 항목이 없습니다</p>{/each}
    {#if plan.windows}<label class="line"><input type="checkbox" bind:checked={places} /> <span class="grow">창 {plan.windows}개를 저장한 위치로 옮기기</span></label>{/if}
    <div class="line"><button class="btn" type="button" data-esc disabled={busy} onclick={() => (plan = null)}>취소</button><button class="btn strong" type="button" disabled={busy || (!chosen.length && !places)} onclick={restore}>{busy ? "여는 중" : "열기"}</button></div>
  </section>
{:else}
  {#each suggestions as s (s.id)}
    <section class="group pad"><p>{s.apps.map(([, n]) => n).join(", ")} 앱을 자주 함께 사용합니다. 프로젝트로 만들까요?</p>
      <div class="line"><button class="btn" type="button" onclick={() => { start(null); if (edit) edit.refs = s.apps.map(([id, label]) => ({ kind: "app", label, targets: { [os]: id } })); }}>만들기</button><button class="btn" type="button" onclick={() => act(async () => { await call("projects.refuse", { id: s.id }); await load(); })}>아니요</button></div></section>
  {/each}
  {#if follow?.byItself}
    <section class="group pad" role="status"><p>“{list.find((p) => p.id === follow?.byItself)?.name}” 프로젝트의 창을 저장한 위치로 옮겼습니다</p><div class="line"><button class="btn" type="button" onclick={() => act(async () => { const r = await call("projects.undo_places", {}); await load(); return `창 ${r.restored}개를 되돌렸습니다. 이번에는 다시 옮기지 않습니다.`; })}>되돌리기</button></div></section>
  {/if}
  {#if tags.length}<div class="line wrap" role="group" aria-label="태그별 보기" style:margin="2px 0 10px"><button class="btn" type="button" aria-pressed={!only} onclick={() => (only = "")}>모두</button>{#each tags as t (t)}<button class="btn" type="button" aria-pressed={only === t} onclick={() => (only = only === t ? "" : t)}>#{t}</button>{/each}</div>{/if}
  {#if picking}
    <section class="group pad"><h3 bind:this={heading} tabindex="-1">“{picking.project.name}” · {review ? "저장할 탭 확인" : "창 배치 저장"}</h3>
      {#if review}
        <div role="status">{review.warnings.join(" · ")}</div>
        {#each review.tabs as tab, i}
          <label class="line"><input type="checkbox" disabled={busy} bind:group={approved} value={i} />
            <span class="grow tab">{tab.label}<small>{tab.targets["any"]}</small></span>
          </label>
        {:else}<p class="dim">저장할 탭이 없습니다</p>{/each}
      {:else}
      {#each [...new Map(picking.windows.map((w) => [w.appId, w.appName])).entries()] as [id, name] (id)}<label class="line"><input type="checkbox" disabled={busy} checked={picking.apps.includes(id)} onchange={() => { if (picking) picking.apps = picking.apps.includes(id) ? picking.apps.filter((x) => x !== id) : [...picking.apps, id]; }} /><AppIcon {id} {name} size={20} /><span class="grow">{name}</span><small>창 {picking.windows.filter((w) => w.appId === id).length}개</small></label>{:else}<p class="dim">열린 창이 없습니다</p>{/each}
        {#if os === "Windows"}<div class="line"><span class="grow">열린 문서도 함께 저장합니다<span class="note">최근에 연 파일만 찾을 수 있습니다. 브라우저 탭은 링크로 직접 추가하세요</span></span></div>
        {:else}
        <div class="line"><span class="grow">열린 문서와 탭도 저장<span class={snapshotReason ? "note" : "why"} id="snapshot-help">{snapshotReason ?? "전에 저장한 문서와 탭은 새 내용으로 바뀝니다"}</span></span>
          <Switch label="열린 문서와 탭도 저장" describedby="snapshot-help" disabled={!!snapshotReason || busy} checked={includeTabs} onchange={(v) => includeTabs = v} />
        </div>
        {/if}
      {/if}
      <div class="line">
        <button class="btn" type="button" data-esc disabled={busy} onclick={() => snapshot(true)}>취소</button>
        <button class="btn strong" type="button" disabled={busy || !picking.apps.length} onclick={() => snapshot()}>{includeTabs && !review ? "탭 확인" : "저장"}</button>
      </div></section>
  {/if}
  <div class="cards">
    {#each shown as p (p.id)}
      <section class="project" aria-label={p.name} {@attach lit(() => (/^#[0-9a-f]{6}$/i.test(p.color) ? (p.color as `#${string}`) : "teal"))}>
        <button class="face" type="button" aria-label={`${p.name} 열기`} onclick={() => ask(p)}><b>{p.name}</b><span>{p.preferred ? "맨 앞에 고정됨" : p.id === follow?.current ? "사용 중" : (p.tags ?? []).map((t) => `#${t}`).join(" ") || `${p.refs.length}개 항목`}</span>
          <span class="icons">{#each p.refs.filter((r) => r.kind === "app" && r.targets[os]).slice(0, 6) as r, i (i)}<AppIcon id={r.targets[os] ?? ""} name={r.label} size={30} />{/each}</span>
          <small>{p.windowCount ? `창 ${p.windowCount}개` : "저장한 창 배치 없음"}{p.snapshotAt ? ` · ${new Date(p.snapshotAt).toLocaleDateString("ko-KR", { month: "long", day: "numeric" })} 저장` : ""}</small></button>
        <div class="line wrap"><button class="btn" type="button" disabled={!!picking} onclick={(event) => { trigger = event.currentTarget; return act(async () => { const windows = await call("window.list", {}); includeTabs = !snapshotReason && !!p.includeTabs; const own = p.refs.filter((r) => r.kind === "app").map((r) => r.targets[os]); const known = [...new Set(windows.map((w) => w.appId))]; picking = { project: p, windows, apps: known.some((id) => own.includes(id)) ? known.filter((id) => own.includes(id)) : known }; await tick(); heading?.focus(); }); }}>창 배치 저장</button><button class="btn" type="button" onclick={() => start(p)}>편집</button>
          <button class="btn" type="button" onclick={() => act(async () => { await save({ ...p, archived: !p.archived }); await load(); })}>{p.archived ? "보관 해제" : "보관"}</button><button class="btn" type="button" onclick={() => act(async () => { await call("projects.delete", { id: p.id }); removed = p.id; await load(); })}>삭제</button></div>
      </section>
    {:else}<Blank pic="layouts" name={archived ? "보관한 프로젝트가 없습니다" : "프로젝트"} hue="teal" why="함께 쓰는 앱, 파일, 창 배치를 저장해 두고 한 번에 엽니다." {...archived ? {} : { label: "만들기", onclick: () => start(null) }} />{/each}
  </div>
  <div class="line wrap"><button class="btn" type="button" onclick={() => start(null)}>새 프로젝트</button>
    {#if removed}<button class="btn" type="button" onclick={() => act(async () => { if (removed) await call("projects.undelete", { id: removed }); removed = null; })}>삭제 취소</button>{/if}
    <button class="btn" type="button" aria-pressed={archived} onclick={() => (archived = !archived)}>{archived ? "사용 중인 프로젝트 보기" : "보관한 프로젝트 보기"}</button>
    <button class="btn" type="button" disabled={!list.length} onclick={() => act(async () => { const r = await call("projects.export", { ids: [] }); if (r.saved) return `프로젝트 ${r.count}개를 저장했습니다. 파일 내용은 들어 있지 않습니다.`; })}>내보내기</button>
    <button class="btn" type="button" onclick={() => act(async () => { offers = await call("projects.open_file", {}); taking = offers.filter((o) => o.merge === "new" || o.merge === "update").map((o) => o.id); })}>가져오기</button></div>
{/if}

{#if follow && !off && !edit && !plan}
  <section class="group pad">
    <div class="line"><span class="grow">창 자동 배치 {follow.on ? "켜짐" : "꺼짐"}</span><button class="btn" type="button" onclick={() => act(async () => { await call("surface.show", { page: "projects" }); })}>설정</button></div>
    {#if follow.history.length}<details><summary>최근 연 기록 {follow.history.length}개</summary>{#each follow.history.slice(0, 10) as h, n (n)}<p class="line"><span class="grow">{h.name}<small>{new Date(h.at).toLocaleString("ko-KR", { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" })}</small></span><small>열림 {h.opened}{h.missing ? ` · 찾을 수 없음 ${h.missing}` : ""}{h.failed ? ` · 실패 ${h.failed}` : ""} · 창 {h.windows}</small></p>{/each}</details>{/if}
  </section>
{/if}
{#if offers.length}
  <section class="group pad">
    <b>가져올 프로젝트</b>
    {#each offers as o (o.id)}<label class="line"><input type="checkbox" checked={taking.includes(o.id)} disabled={o.merge === "same"} onchange={() => (taking = taking.includes(o.id) ? taking.filter((x) => x !== o.id) : [...taking, o.id])} /><span class="grow">{o.name}<small>{mergeText[o.merge]}</small></span></label>{/each}
    <div class="line"><button class="btn" type="button" disabled={!taking.length} onclick={() => act(async () => { const r = await call("projects.accept", { ids: taking }); offers = []; await load(); return `프로젝트 ${r.count}개를 가져왔습니다.`; })}>가져오기</button><button class="btn" type="button" data-esc onclick={() => (offers = [])}>취소</button></div>
  </section>
{/if}
{#if report}
  <section class="group pad" aria-live="polite">
    <b>결과</b>
    {#each report.refs as r, i (i)}<div class="line"><span class="grow">{r.label}</span><State tone={outcomeText[r.outcome][1]} text={outcomeText[r.outcome][0]} /></div>{/each}
    {#each report.windows as w, i (i)}<div class="line"><span class="grow">{w.appName} 창</span><span class="dim">{placeText[w.outcome]}</span></div>{/each}
    <div class="line">{#if report.windows.length}<button class="btn" type="button" onclick={() => act(async () => { const r = await call("projects.undo_places", {}); report = null; return `창 ${r.restored}개를 원래 위치로 되돌렸습니다.`; })}>창 위치 되돌리기</button>{/if}<button class="btn" type="button" data-esc onclick={() => (report = null)}>닫기</button></div>
  </section>
{/if}

{#snippet step(s: PlanStep)}
  <label class="line"><input type="checkbox" checked={chosen.includes(s.index)} disabled={s.state === "missing" || s.state === "needs_mapping"} onchange={() => (chosen = chosen.includes(s.index) ? chosen.filter((x) => x !== s.index) : [...chosen, s.index])} />
    <span class="grow">{s.label}<small>{KIND[s.kind]}</small></span><State tone={stateText[s.state][1]} text={stateText[s.state][0]} /></label>
  {#if s.state === "missing" || s.state === "needs_mapping"}<div class="line fix">{#if s.kind === "app"}<select class="btn grow" aria-label={`${s.label} 대신 사용할 앱`} value="" onchange={(e) => { const id = e.currentTarget.value; if (id) void relink(s.index, id); }}><option value="">대신 사용할 앱 선택…</option>{#each apps as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select>{:else}<button class="btn" type="button" onclick={() => relinkFile(s.index, s.kind === "folder")}>다시 선택…</button>{/if}</div>{/if}
{/snippet}

<style>
  .cards { display: grid; gap: 8px; margin-bottom: 10px; } .project { padding: 0 16px 14px; }
  .face { display: grid; justify-items: start; gap: 1px; width: 100%; padding: 16px 0 14px; border: 0; background: none; color: inherit; text-align: left; } .face b { font-size: 19px; font-weight: 700; line-height: 1.2; } .face > span { color: var(--dim); font-size: 15px; font-weight: 550; } .face .icons { display: flex; gap: 6px; min-height: 30px; margin: 14px 0 8px; }
  .fix { padding-left: 26px; } details summary { min-height: 28px; }
  .pad { display: grid; gap: 9px; margin-bottom: 8px; padding: 12px; }
  .line { display: flex; align-items: center; gap: 8px; }
  .wrap { flex-wrap: wrap; }
  .grow { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .dot { width: 26px; height: 26px; flex: none; padding: 0; border: 0; border-radius: 50%; }
  .dot[aria-checked="true"] { outline: 2px solid var(--focus); outline-offset: 2px; }
  small { display: block; color: var(--dim); font-size: 12px; }
  input[type="text"] { width: 100%; }
  textarea { height: 64px; }
  h3 { margin: 0; font-size: inherit; } h3:focus { outline: none; } .tab { display: grid; overflow-wrap: anywhere; } .tab small { color: var(--dim); }
</style>
