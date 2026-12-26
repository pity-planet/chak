/** What was chosen for the side panel and everything that comes out of an edge, kept fresh while a settings page is open. */
import { onMount } from "svelte";
import { call, subscribe, type SlidePrefs } from "../lib/api";
import type { Act } from "./index";

export function slidePrefs(act: () => Act) {
  let now = $state<SlidePrefs | null>(null);
  const load = async () => { try { now = await call("slide.get", {}); } catch { /* Its function is off: there is nothing to choose. */ } };
  onMount(() => {
    void load();
    const stop = subscribe(({ type, payload }) => { if (type === "slide.changed") now = payload as SlidePrefs; }, () => void load());
    return () => void stop.then((f) => f());
  });
  return {
    get now() { return now; },
    set: (change: Partial<Omit<SlidePrefs, "floating">>) => act()(async () => { now = await call("slide.set", change); }),
  };
}
export const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");
