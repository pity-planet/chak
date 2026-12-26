import { onMount } from "svelte";
import { call, subscribe, type ItemKind, type ItemOf } from "../lib/api";
import { today } from "./dates";
export * from "./dates";

/**
 * Calls back when another day begins, for as long as the component lives. One timer a day; a computer that slept over
 * midnight is caught when the page is looked at again.
 */
export function onDay(turn: () => void) {
  onMount(() => {
    let day = today(), timer = 0;
    const look = () => {
      clearTimeout(timer);
      const next = new Date();
      next.setHours(24, 0, 0, 200);
      timer = window.setTimeout(look, Math.max(500, next.getTime() - Date.now()));
      if (today() !== day) { day = today(); turn(); }
    };
    look();
    const seen = () => { if (!document.hidden) look(); };
    document.addEventListener("visibilitychange", seen);
    window.addEventListener("ol:day", look);
    return () => { clearTimeout(timer); document.removeEventListener("visibilitychange", seen); window.removeEventListener("ol:day", look); };
  });
}

/** Loads one kind of item and keeps it fresh for as long as the component lives. */
export function live<K extends ItemKind>(kind: K, set: (items: ItemOf[K][]) => void, query: () => string = () => "") {
  // Off, or closing: what is shown stays, and the page around it says what can be done.
  const load = async () => { try { set((await call("items.list", { kind, today: today(), query: query() || null })) as ItemOf[K][]); } catch { /* See above. */ } };
  onDay(() => void load());
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => {
      const p = payload as { kind?: string; visible?: boolean } | null;
      if ((type === "items.changed" && p?.kind === kind) || (type === "modules.changed" && (payload as { enabled: boolean }).enabled) || (type === "slide.visibility" && p?.visible)) void load();
    }, () => void load());
    return () => void stop.then((f) => f());
  });
  return load;
}
