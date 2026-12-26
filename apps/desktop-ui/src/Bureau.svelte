<script lang="ts">
  /** Office documents: a tray of files on top, one kind of work below, results at the end. */
  import Blank from "./look/Blank.svelte";
  import { onMount } from "svelte";
  import { call, subscribe, type BureauState, type BureauInput, type BureauReview, type AiReady, type BureauWork, type PaperOut, type PaperView, type PiiKind, type TableSchema } from "./lib/api";
  import Ask from "./lib/Ask.svelte";
  import { preview } from "./lib/preview";
  import State from "./lib/State.svelte";
  import Switch from "./lib/Switch.svelte";
  import Redact from "./Redact.svelte";

  let { act }: { act: (work: () => Promise<unknown>, done?: string) => Promise<void> } = $props();
  const TABS = [["take", "내용 추출"], ["mask", "가리기"], ["merge", "취합·보고서"], ["compare", "비교"], ["evidence", "증빙 묶기"]] as const;
  const FORMATS = { txt: "텍스트", csv: "CSV", docx: "Word", xlsx: "Excel", hwpx: "한글(HWPX)", hwp: "한글(HWP)", pdf: "PDF", image: "이미지", protected: "보호됨", unknown: "알 수 없음" } as const;
  const KINDS: [PiiKind, string][] = [["resident", "주민등록번호"], ["foreign", "외국인등록번호"], ["phone", "전화번호"], ["email", "이메일"], ["card", "카드번호"], ["account", "계좌번호"], ["passport", "여권번호"], ["license", "운전면허번호"], ["address", "주소"], ["business", "사업자등록번호"]];
  const DOES: Record<string, string> = { take: "내용 추출", mask: "개인정보 가리기", merge: "취합", report: "보고서", compare: "비교", evidence: "증빙 묶기" };
  let s = $state<BureauState | null>(null);
  let off = $state(false);
  let every = $state(false);
  let tab = $state<(typeof TABS)[number][0]>("take");
  let chosen = $state<number[]>([]);
  let letters = $state(false);
  let out = $state<PaperOut>("xlsx");
  let kinds = $state<PiiKind[]>(KINDS.map(([k]) => k));
  let words = $state("");
  let view = $state<(PaperView & { id: number }) | null>(null);
  let ai = $state(false);
  let columns = $state<(TableSchema["columns"][number] & { use: boolean; key: boolean; files: number; alias: string })[]>([]);
  let title = $state("");

  const load = async () => {
    try {
      const r = await call("bureau.state", {});
      const fresh = r.papers.filter((p) => p.can.extract && !s?.papers.some((o) => o.id === p.id)).map((p) => p.id);
      chosen = [...chosen.filter((id) => r.papers.some((p) => p.id === id)), ...fresh.filter((id) => !chosen.includes(id))];
      s = r;
      off = false;
    } catch { off = true; }
  };
  onMount(() => {
    void load();
    const stop = subscribe(({ type }) => { if (type === "bureau.changed" || type === "modules.changed") void load(); }, () => void load());
    return () => void stop.then((f) => f());
  });
  const plain = $derived(s?.papers.some((p) => chosen.includes(p.id) && (p.format === "txt" || p.format === "csv")) ?? false);
  const wordList = $derived(words.split(/[,\n]/).map((w) => w.trim()).filter((w) => w.length > 1));
  const pictures = $derived(s?.papers.some((p) => chosen.includes(p.id) && (p.format === "pdf" || p.format === "image")) ?? false);
  const schema = $derived<TableSchema>({
    columns: columns.filter((c) => c.use).map(({ name, alias, required, kind }) => ({ name, aliases: alias.split(",").map((a) => a.trim()).filter(Boolean), required, kind })),
    keys: columns.filter((c) => c.use && c.key).map((c) => c.name),
  });
  let input = $state<BureauInput>({ encoding:"auto", locale:"ko" });
  let normalize = $state({spaces:false, breaks:false, characters:false});
  let format = $state<PaperOut>("docx");
  let plan = $state<BureauReview|null>(null);
  let signature = $state("");
  let ready = $state<AiReady|null>(null);
  let answer = $state("");
  let areas = $state<number[][]>([]);
  let digest = $state("");
  let filter = $state({name:"", project:"", date:""});
  let needs = $state("");
  let selected = $state<boolean[]>([]);
  let seen = $state("");
  const key = $derived(JSON.stringify([chosen,schema,input,letters]));
  const maskKey = $derived(JSON.stringify([chosen,kinds,wordList,letters,input]));
  const reviewed = $derived(signature===key ? plan : null);
  const files = $derived(s?.papers.filter(p=>chosen.includes(p.id)) ?? []);
  const sheet = $derived(tab === "mask" && files.length === 1 && files[0]?.format === "pdf" ? (files[0] ?? null) : null);
  /** Every find is on the list, none left out for length. */
  const all = $derived(view !== null && view.hits.length === view.counts.reduce((n, c) => n + c.count, 0));
  const checklist = $derived(needs.split("\n").map(n=>n.trim()).filter(Boolean).map(n=>({n,matches:files.filter(p=>p.name.toLowerCase().includes(n.toLowerCase()))})));
  const review = (file?:number) => act(async()=>{
    const stamp=key;
    ready=null; answer="";
    plan=await call("bureau.review",{ids:[...chosen],schema:$state.snapshot(schema),letters,input:{...input},...(file && reviewed ? {retry:reviewed.ticket,file}:{})});
    signature=stamp;
  });
  const folder = () => act(async()=>{
    const r=await call("bureau.folder",{...filter});
    await load();
    if(r.problems.length) throw new Error(r.problems.map(p=>p.join(" · ")).join("\n"));
  });
  const run = (work: BureauWork) => act(() => call("bureau.run", { ids: [...chosen], input:{...input}, work: $state.snapshot(work) as BureauWork }));
  const look = (id: number) => act(async () => { const stamp=maskKey; view = { id, ...(await call("bureau.look", { input:{...input},id, letters, kinds: tab === "mask" ? [...kinds] : [], words: tab === "mask" ? wordList : [] })) }; selected=view.hits.map(()=>true); seen=stamp; ai = (await call("ai.status", {})).prefs.provider !== "none"; });
  const find = () => act(async () => {
    const found = await call("bureau.headings", { input:{...input},ids: [...chosen] });
    if (!found.length) throw new Error("선택한 문서에서 제목 행이 있는 표를 찾지 못했습니다.");
    // The same heading written with other spaces, or the two usual words for a name, is one column.
    const bare = (t: string) => t.replace(/\s/g, "").replace(/^성명$/, "이름");
    const groups: Record<string, [string, number][]> = {};
    for (const h of found) (groups[bare(h[0])] ??= []).push(h);
    columns = Object.values(groups).map((g) => {
      const name = [...g].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "", files = g.reduce((n, [, f]) => n + f, 0), word = bare(name);
      return { name, files, alias: g.map(([n]) => n).filter((n) => n !== name).join(", "), aliases: [], use: files > 1 || chosen.length === 1, key: /^(이름|번호|사번|학번|id)$/i.test(word), required: false, kind: /(점수|금액|수량|인원|합계|평점|총점|배점|단가|비용)$/.test(word) ? "number" : /(일자|날짜|일시|생년월일)$/.test(word) ? "date" : "text" };
    });
  });
</script>

{#if off}
  <Blank pic="notes" name="문서 도구" hue="ember" why="한글·Word·Excel·PDF 문서의 내용을 추출하고, 개인정보를 가리고, 표를 합치고, 비교합니다. 원본은 바꾸지 않습니다." label="켜기" onclick={() => act(async () => { await call("modules.set", { id: "bureau", enabled: true }); await load(); })} />
{:else if s}
  <div class="seg tabs" role="radiogroup" aria-label="할 일">{#each TABS as [id, name] (id)}<button type="button" role="radio" aria-checked={tab === id} onclick={() => { tab = id; view = null; }}>{name}</button>{/each}</div>
  <div class="group tray">
    <div class="papers">{#each s.papers as p (p.id)}
      <div class="row"><input type="checkbox" checked={chosen.includes(p.id)} disabled={!p.can.extract && tab !== "evidence"} aria-label={`${p.name} 선택`} onchange={() => (chosen = chosen.includes(p.id) ? chosen.filter((x) => x !== p.id) : [...chosen, p.id])} />
        <span class="grow name">{p.name}<span class="note">{FORMATS[p.format]}{!p.can.extract || p.format === "hwp" || (tab === "mask" && p.can.why) ? ` · ${p.can.why}` : ""}</span></span>
        {#if p.can.extract}<button class="btn" type="button" aria-label={`${p.name} 보기`} onclick={() => look(p.id)}>보기</button>{/if}
        <button class="btn" type="button" aria-label={`${p.name} 제거`} onclick={() => act(() => call("bureau.remove", { ids: [p.id] }))}>제거</button></div>
    {/each}</div>
    <div class="row"><span class="grow">{s.papers.length ? `${s.papers.length}개 중 ${chosen.length}개 선택됨` : "한글 · Word · Excel · PDF · 이미지"}<span class="why">원본은 바꾸지 않고, 결과를 같은 폴더에 새 파일로 저장합니다.</span></span>
      {#if s.papers.length > 1}<button class="btn" type="button" onclick={() => act(() => call("bureau.remove", { ids: s?.papers.map((p) => p.id) ?? [] }))}>모두 제거</button>{/if}
      <button class="btn" type="button" onclick={() => act(async () => { const r = await call("bureau.add", {}); if (r.problems.length) throw new Error(r.problems.map(([n, w]) => `${n}: ${w}`).join("\n")); })}>문서 추가</button></div>
    {#if pictures && tab !== "evidence"}<div class="row"><span class="grow">이미지 속 글자 인식<span class="why">이 컴퓨터 안에서만 처리합니다. 틀리게 읽을 수 있습니다.</span></span><Switch checked={letters} label="이미지 속 글자 인식" onchange={(v) => (letters = v)} /></div>{/if}
    {#if plain && tab !== "evidence"}<div class="row"><span class="grow">글자 인코딩</span><select class="btn" bind:value={input.encoding} aria-label="글자 인코딩"><option value="auto">자동</option><option value="utf8">UTF-8</option><option value="korean">EUC-KR</option></select></div>{/if}
    {#if tab === "merge" && s.papers.length}<div class="row"><span class="grow">숫자·날짜 형식</span><select class="btn" bind:value={input.locale} aria-label="숫자·날짜 형식"><option value="ko">한국</option><option value="us">미국 (월/일/년)</option><option value="de">독일 (일.월.년, 소수 쉼표)</option></select></div>{/if}
  </div>

  {#if view && (tab !== "mask" || seen === maskKey)}
    <div class="group pad"><div class="line"><b class="grow">{view.name}</b><button class="btn" type="button" data-esc onclick={() => (view = null)}>닫기</button></div>
      {#each view.warnings.slice(0, 5) as w, i (i)}<p class="warn">{w}</p>{/each}
      {#if tab === "mask"}
        <p>{view.counts.length ? view.counts.map((c) => `${c.label} ${c.count}`).join(", ") : "개인정보를 찾지 못했습니다"}<span class="why">빠지거나 잘못 찾은 것이 있을 수 있으니 확인하세요.</span></p>
        <div class="paper">{#each view.hits as h, i (i)}<label><input type="checkbox" bind:checked={selected[i]} /><span class="grow">{h.text}</span><span class="at">{h.at}</span></label>{/each}</div>
      {:else}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="paper" tabindex="0" role="region" aria-label="내용">{#each view.lines as l, i (i)}<p><span class="at">{l.at}</span>{l.text}</p>{:else}<p class="dim">내용이 없습니다</p>{/each}</div>
        {#if view.total > view.lines.length}<p class="dim">{view.lines.length} / {view.total.toLocaleString("ko-KR")}줄</p>{/if}
        {#if ai}{#key view.id}<Ask paper={view.id} words={wordList} {act} />{/key}{/if}
      {/if}
    </div>
  {/if}

  <div class="group pad work">
    {#if tab === "take"}
      <div class="line"><span class="grow">새 파일 형식</span><select class="btn" bind:value={out} aria-label="새 파일 형식"><option value="xlsx">Excel</option><option value="csv">CSV</option><option value="docx">Word</option><option value="markdown">Markdown</option></select><button class="btn strong" type="button" disabled={!chosen.length} onclick={() => run({ kind: "take", out, letters })}>추출</button></div>
    {:else if tab === "mask"}
      {#if sheet}
                {#key sheet.id}<Redact id={sheet.id} bind:areas bind:digest {act} />{/key}
        <div class="line"><span class="grow"></span><button class="btn strong" type="button" disabled={!areas.length || !digest} onclick={() => run({ kind: "raster", digest, areas: $state.snapshot(areas) })}>{areas.length}곳 가리기</button></div>
      {:else}
        <div class="kinds" role="group" aria-label="가릴 개인정보">{#each KINDS as [id, name] (id)}<button class="chip" type="button" aria-pressed={kinds.includes(id)} onclick={() => (kinds = kinds.includes(id) ? kinds.filter((k) => k !== id) : [...kinds, id])}>{name}</button>{/each}</div>
        <textarea bind:value={words} placeholder="더 가릴 단어 (쉼표로 구분)" aria-label="더 가릴 단어"></textarea>
        {#if files.some((p) => p.format === "pdf")}<p class="warn">PDF는 한 번에 하나만 선택하세요</p>
        {:else if view && seen === maskKey && chosen.length === 1 && chosen[0] === view.id && view.hits.length}
          <div class="line"><span class="grow dim">{all ? "" : "400곳이 넘어 가릴 수 없습니다. 종류를 줄이세요."}</span><button class="btn strong" type="button" disabled={!selected.some(Boolean) || !all} onclick={() => view && run({ kind: "mask", kinds: [...kinds], words: wordList, letters, choices: view.hits.map((h, i) => [h.text, selected[i] ?? true]) })}>{selected.filter(Boolean).length}곳 가리기</button></div>
        {:else}<div class="line"><span class="grow"></span><button class="btn strong" type="button" disabled={!chosen.length || (!kinds.length && !wordList.length)} onclick={() => run({ kind: "mask", kinds: [...kinds], words: wordList, letters })}>모두 가리기</button></div>{/if}
      {/if}
    {:else if tab === "merge"}
      {#if columns.length}
        <table><thead><tr><th></th><th>항목</th><th>같은 뜻의 이름</th><th>종류</th><th>필수</th><th>사람 구분</th></tr></thead><tbody>
          {#each columns as c (c.name)}<tr><td><input type="checkbox" bind:checked={c.use} aria-label={`${c.name} 포함`} /></td><td>{c.name}<span class="note">파일 {c.files}개</span></td><td><input type="text" bind:value={c.alias} disabled={!c.use} placeholder="성명, 이름" aria-label={`${c.name}와 같은 뜻의 이름`} /></td>
            <td><select class="btn" bind:value={c.kind} disabled={!c.use} aria-label={`${c.name} 종류`}><option value="text">텍스트</option><option value="number">숫자</option><option value="date">날짜</option></select></td><td><input type="checkbox" bind:checked={c.required} disabled={!c.use} aria-label={`${c.name} 필수`} /></td><td><input type="checkbox" bind:checked={c.key} disabled={!c.use} aria-label={`${c.name} 항목으로 사람 구분`} /></td></tr>{/each}
        </tbody></table>
        <div class="line"><span class="grow"></span><button class="btn" type="button" onclick={find}>다시 찾기</button><button class="btn strong" type="button" disabled={!schema.columns.length || !chosen.length} onclick={() => review()}>미리보기</button></div>
        {#if reviewed}
          {#each reviewed.states.filter((f) => f.error) as f (f.id)}<div class="line"><span class="grow"><b>{f.name}</b><br /><span class="warn">{f.error}</span></span><button class="btn" type="button" onclick={() => review(f.id)}>이 파일 다시 시도</button></div>{/each}
          {#each reviewed.sheets as [name, rows] (name)}
            <details open={name === "확인할 것"}><summary>{name} <span class="dim">{Math.max(0, rows.length - 1)}줄</span></summary><!-- svelte-ignore a11y_no_noninteractive_tabindex --><div class="paper" tabindex="0" role="region" aria-label={name}><table><tbody>{#each rows.slice(0, 200) as row, i (i)}<tr class={{ head: i === 0 }}>{#each row as cell, n (n)}<td>{cell}</td>{/each}</tr>{/each}</tbody></table></div></details>
          {/each}
          {#if reviewed.states.every((f) => !f.error)}
            <div class="line"><span class="grow">합친 표</span><button class="btn strong" type="button" onclick={() => reviewed && run({ kind: "merge", ticket: reviewed.ticket, schema, letters })}>저장</button></div>
            <div class="line"><input class="grow" type="text" bind:value={title} maxlength="80" placeholder="보고서 제목" aria-label="보고서 제목" /><select class="btn" aria-label="보고서 형식" bind:value={format}><option value="docx">Word</option><option value="markdown">Markdown</option><option value="xlsx">Excel</option></select><button class="btn strong" type="button" onclick={() => reviewed && run({ kind: "report", schema, title, out: format, letters, ticket: reviewed.ticket })}>저장</button></div>
            <div class="line"><span class="grow">AI로 보고서 초안 쓰기</span><button class="btn" type="button" onclick={() => act(async () => { if (reviewed) ready = await call("bureau.draft", { ticket: reviewed.ticket }); })}>보낼 글 확인</button></div>
            {#if ready && !ready.outside}<p>{ready.to} · {ready.instruction}</p><!-- svelte-ignore a11y_no_noninteractive_tabindex --><div class="paper" tabindex="0" role="region" aria-label="보낼 글"><pre {@attach preview(ready.ticket)}>{ready.text}</pre></div>
              <div class="line"><span class="grow"></span><button class="btn" type="button" data-esc onclick={() => (ready = null)}>취소</button><button class="btn strong" type="button" onclick={() => act(async () => { if (ready) { const r = await call("ai.send", { ticket: ready.ticket }); answer = r.text + (r.cut ? " (답이 길어 중간에 끊겼습니다)" : ""); ready = null; } })}>초안 쓰기</button></div>{/if}
            {#if answer}<p class="dim">AI가 쓴 글이라 틀릴 수 있습니다</p><!-- svelte-ignore a11y_no_noninteractive_tabindex --><div class="paper" tabindex="0" role="region" aria-label="초안"><pre>{answer}</pre></div>{/if}
          {/if}
        {/if}
      {:else}<div class="line"><span class="grow">여러 문서의 표를 하나로 합칩니다</span><button class="btn strong" type="button" disabled={!chosen.length} onclick={find}>표 찾기</button></div>{/if}
    {:else if tab === "compare"}
      {#if chosen.length === 2}<div class="line"><span class="grow">{s.papers.find((p) => p.id === chosen[0])?.name} → {s.papers.find((p) => p.id === chosen[1])?.name}</span><button class="btn" type="button" aria-label="순서 바꾸기" onclick={() => (chosen = [...chosen].reverse())}>⇄</button></div>{/if}
      <div class="kinds" role="group" aria-label="무시할 차이">{#each [["spaces", "띄어쓰기 무시"], ["breaks", "줄바꿈 무시"], ["characters", "전각·반각 무시"]] as const as [id, name] (id)}<button class="chip" type="button" aria-pressed={normalize[id]} onclick={() => (normalize[id] = !normalize[id])}>{name}</button>{/each}</div>
      <div class="line"><span class="grow">{chosen.length === 2 ? "바뀐 곳을 Excel 파일로 저장합니다" : "비교할 문서 두 개를 선택하세요"}</span><button class="btn strong" type="button" disabled={chosen.length !== 2} onclick={() => run({ kind: "compare", letters, normalize })}>비교하기</button></div>
    {:else}
      <div class="line"><span class="grow">폴더에서 찾기</span><input type="text" placeholder="파일 이름" aria-label="파일 이름" bind:value={filter.name} /><input type="text" placeholder="사업 이름" aria-label="사업 이름" bind:value={filter.project} /><input type="date" aria-label="파일 이름의 날짜" bind:value={filter.date} /><button class="btn" type="button" onclick={folder}>폴더 선택…</button></div>
      <textarea placeholder="꼭 필요한 증빙을 한 줄에 하나씩 입력하세요" aria-label="꼭 필요한 증빙" bind:value={needs}></textarea>
      {#each checklist as item, i (i)}<div class="line"><State tone={item.matches.length === 1 ? "good" : item.matches.length ? "wait" : "bad"} text={item.matches.length === 0 ? "없음" : item.matches.length > 1 ? "여러 개" : "있음"} /><span class="grow">{item.n}<span class="note">{item.matches.map((p) => p.name).join(", ")}</span></span></div>{/each}
      {#each files.filter((f) => files.some((o) => o.id !== f.id && o.name === f.name)) as f (f.id)}<p class="warn">같은 이름의 파일이 있습니다: {f.name}</p>{/each}
      <div class="line"><span class="grow">ZIP 파일 하나로 묶습니다</span><button class="btn strong" type="button" disabled={!chosen.length} onclick={() => run({ kind: "evidence", needs: checklist.map((item) => item.n) })}>{chosen.length}개 묶기</button></div>
    {/if}
  </div>

  {#if s.jobs.length}
    <h2>최근 작업</h2>
    <div class="group">
      {#each s.jobs.slice(0, every ? 100 : 5) as j (j.id)}
        <div class="row"><span class="grow name">{j.file ?? j.title}<span class="note">{[DOES[j.kind] ?? "PDF 영역 가리기", j.error ?? j.said ?? ""].filter(Boolean).join(" · ")}</span></span>
          {#if j.status === "succeeded"}<button class="btn" type="button" onclick={() => act(() => call("bureau.reveal", { job: j.id }))}>열기</button>
          {:else if j.status === "failed"}<State tone="bad" text="실패" /><button class="btn" type="button" onclick={() => act(() => call("bureau.retry", { job: j.id }))} aria-label={`${j.file ?? j.title} 다시 시도`}>다시 시도</button>
          {:else}<State tone="wait" text={j.progress ? `${Math.round(j.progress * 100)}%` : "진행 중"} /><button class="btn" type="button" onclick={() => act(() => call("bureau.cancel", { job: j.id }))}>중지</button>{/if}</div>
      {/each}
      <div class="row">{#if s.jobs.length > 5}<button class="btn" type="button" aria-expanded={every} onclick={() => (every = !every)}>{every ? "간단히 보기" : `모두 보기 (${s.jobs.length})`}</button>{/if}<button class="btn" type="button" onclick={() => act(() => call("bureau.clear", {}))}>기록 삭제</button></div>
    </div>
  {/if}
{/if}

<style>
  .grow { flex: 1; min-width: 0; }
  .name { overflow-wrap: anywhere; }
  .pad { display: grid; gap: 10px; margin-bottom: 14px; padding: 14px; }
  .pad p { margin: 0; }
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .tabs { margin: 0 0 12px; } .tray { margin-bottom: 12px; } .papers { max-height: 268px; overflow: auto; }
  .kinds { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { height: 30px; padding: 0 13px; border: 0; border-radius: 15px; background: var(--entry); font-size: 13px; } .chip[aria-pressed="true"] { background: var(--selected); color: var(--on-selected); }
  .paper label { display: flex; align-items: center; gap: 9px; padding: 4px 0; } .paper pre { margin: 0; font: inherit; white-space: pre-wrap; } .paper .head { color: var(--dim); }
  summary { padding: 4px 0; }
  .paper { max-height: 260px; overflow: auto; padding: 10px 12px; border-radius: 14px; background: var(--entry); font-size: 13px; user-select: text; -webkit-user-select: text; }
  .paper p { margin: 0 0 4px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .at { margin-right: 10px; color: var(--dim); font-size: 11.5px; user-select: none; -webkit-user-select: none; }
  .warn { color: var(--wait); }
  textarea { height: 56px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { color: var(--dim); font-weight: 500; text-align: left; }
  td, th { padding: 4px 8px 4px 0; }
  td input[type="text"] { width: 120px; }
</style>
