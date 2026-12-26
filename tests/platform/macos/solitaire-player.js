// Plays real solitaire games by pressing the real buttons, until one is won. Knows only what the labels say.
(async () => {
  const nap = () => new Promise((r) => setTimeout(r, 0));
  const RANK = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"], SUIT = ["스페이드", "하트", "클럽", "다이아몬드"];
  const say = (text) => window.__TAURI_INTERNALS__.invoke("dispatch", { request: { schemaVersion: 1, requestId: crypto.randomUUID(), command: "items.put", args: { kind: "note", id: null, body: { text } }, source: "local-ui" } });
  const read = () => {
    const piles = [...document.querySelectorAll(".table > div")], order = [7, 8, 9, 10, 11, 12, 0, 1, 2, 3, 4, 5, 6], out = {};
    piles.forEach((p, n) => {
      const z = order[n], cards = [...p.querySelectorAll("button")].map((b) => {
        const m = b.getAttribute("aria-label").match(/(스페이드|하트|클럽|다이아몬드) (A|K|Q|J|10|[2-9])$/);
        return { b, s: m ? SUIT.indexOf(m[1]) : -1, r: m ? RANK.indexOf(m[2]) : -1 };
      });
      out[z] = { cards, hidden: Number(p.querySelector("button")?.getAttribute("aria-label").match(/뒷면 (\d+)장/)?.[1] ?? 0) };
    });
    return out;
  };
  const top = (p) => p.cards.at(-1), full = (c) => c && c.r >= 0;
  const press = async (a, b) => { a.b.click(); await nap(); (b.b.isConnected ? b.b : b.again()).click(); await nap(); };
  let games = 0, moves = 0, best = 0;
  for (; games < 150; games++) {
    [...document.querySelectorAll("button")].find((b) => b.textContent === "새 판").click(); await nap();
    let idle = 0;
    while (idle < 30) {
      const t = read(), base = [9, 10, 11, 12];
      const up = base.reduce((n, z) => n + (full(top(t[z])) ? top(t[z]).r + 1 : 0), 0);
      best = Math.max(best, up);
      if (document.querySelector('[role="status"]')?.textContent.includes("완성")) { await say(`SOLITAIRE won ${games + 1} ${moves}`); return; }
      let to = null, from = null;
      const src = [...[0, 1, 2, 3, 4, 5, 6].map((z) => [z, top(t[z])]), [8, top(t[8])]].filter(([, c]) => full(c));
      for (const [, c] of src) { const f = top(t[9 + c.s]); if ((full(f) ? f.r : -1) === c.r - 1) { from = c; to = f; break; } }
      const fits = (c, z) => { const d = top(t[z]); return full(d) ? d.r === c.r + 1 && d.s % 2 !== c.s % 2 : c.r === 12; };
      if (!from) for (const z of [6, 5, 4, 3, 2, 1, 0]) {
        const c = t[z].cards[0];
        if (!full(c) || (c.r === 12 && !t[z].hidden) || (!t[z].hidden && c.r !== 12 && false)) continue;
        const d = [0, 1, 2, 3, 4, 5, 6].find((x) => x !== z && fits(c, x) && (t[z].hidden || c.r !== 12));
        if (d !== undefined && (t[z].hidden || full(top(t[d])))) { from = c; to = top(t[d]); break; }
      }
      if (!from && full(top(t[8]))) { const c = top(t[8]), d = [0, 1, 2, 3, 4, 5, 6].find((x) => fits(c, x)); if (d !== undefined) { from = c; to = top(t[d]); } }
      if (from) { await press(from, to); moves++; idle = 0; } else { t[7].cards[0].b.click(); await nap(); idle++; }
    }
  }
  await say(`SOLITAIRE gave up ${games} ${moves} best ${best}`);
})().catch((e) => window.__TAURI_INTERNALS__.invoke("dispatch", { request: { schemaVersion: 1, requestId: crypto.randomUUID(), command: "items.put", args: { kind: "note", id: null, body: { text: "SOLITAIRE error " + e } }, source: "local-ui" } }));
