/** Which hue belongs to which function. The same one wherever it appears: as a page, a card, a tile or a drop. */
import type { Name } from "./light";
import type { Wish } from "./light.svelte";
import type { Glance } from "./cards";

export const PAGE: Record<string, Name> = {
  today: "ink", windows: "sky", dock: "violet", layouts: "teal", progress: "ember", recall: "dusk", pomodoro: "lime",
  palette: "sky", drop: "teal", confirm: "steel", challenge: "clay",
  // Only in the settings window; the others have the hue they have in the panel.
  overview: "ink", features: "sky", permissions: "steel", menubar: "teal", taskbar: "teal", iphone: "sky", panel: "ink", music: "rose", songs: "rose", pad: "violet", edges: "teal", dial: "sun", ring: "coral", hotkeys: "violet", keys: "lilac", search: "sky", files: "teal", shot: "ember",
  storage: "sun", atlas: "dusk", projects: "teal", bureau: "ember", flow: "lime", operator: "coral", usage: "violet", ai: "lilac", remote: "teal", share: "sky", look: "rose", activity: "ink", general: "steel",
};
export const pageHue = (page: string): Name => PAGE[page] ?? "sky";

/** The light of a card rests where its value is: at the hour of the clock, at the charge of the battery. */
export function seat(g: Glance): Wish {
  const s = g.shape, hue = g.field;
  if (!s) return { hue };
  const part = (v: number) => Math.min(1, Math.max(0, v));
  switch (s.kind) {
    case "scale": case "slider": case "wave": return { hue, x: 0.1 + 0.8 * part(s.at), y: 0.62 };
    case "arc": return { hue, x: 0.2 + 0.6 * part(s.at), y: 0.62 - 0.34 * Math.sin(Math.PI * part(s.at)) };
    case "ring": case "fan": { const a = part(s.at) * 2 * Math.PI; return { hue, x: 0.5 + 0.34 * Math.sin(a), y: 0.5 - 0.34 * Math.cos(a) }; }
    case "bars": return { hue, x: s.now === undefined ? 0.7 : (s.now + 0.5) / Math.max(1, s.values.length), y: 0.7 };
    case "marks": return { hue, x: part(s.now), y: 0.68 };
    case "beads": return { hue, x: 0.15 + 0.7 * (s.on.filter(Boolean).length / Math.max(1, s.on.length)), y: 0.64 };
    default: return { hue };
  }
}

export const NEEDLE = "#FF6A00";
export const SWATCHES = ["sky", "violet", "lilac", "rose", "ember", "sun", "lime", "teal", "coral", "steel"] as const;
