/** What the person chose for every window: light or dark, colours, contrast, motion and the size of the text. What the
    system asks for counts as well. */
import { call, DEFAULT_SETTINGS, subscribe, type Settings } from "../lib/api";

type Part = "theme" | "motion" | "contrast" | "palette" | "text";
const asks = { dark: matchMedia("(prefers-color-scheme: dark)"), calm: matchMedia("(prefers-reduced-motion: reduce)"), more: matchMedia("(prefers-contrast: more)") };
let last: Settings = DEFAULT_SETTINGS;
let parts: readonly Part[] = ["theme", "motion", "contrast", "palette", "text"];

export function paint(s: Settings = last) {
  last = s;
  const all: Record<Part, string> = {
    theme: s.theme === "system" ? (asks.dark.matches ? "dark" : "light") : s.theme,
    motion: asks.calm.matches ? "reduced" : s.motion,
    contrast: asks.more.matches ? "high" : s.contrast,
    palette: s.palette,
    text: s.textSize,
  };
  for (const p of parts) document.documentElement.dataset[p] = all[p];
}
/** For windows that do nothing else with the settings. Some take only a part: the Dock is black whatever is chosen. */
export function follow(only: readonly Part[]): () => void {
  parts = only;
  paint();
  const load = () => void call("settings.get", {}).then(paint, () => {});
  load();
  const stop = subscribe(({ type, payload }) => { if (type === "settings.changed") paint(payload as Settings); }, load);
  return () => void stop.then((f) => f());
}
for (const m of Object.values(asks)) m.addEventListener("change", () => paint());
