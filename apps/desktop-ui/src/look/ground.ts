import { colour } from "./light";
import { SWATCHES } from "./hues";
import type { AmbientState } from "../lib/api";
import type { Rgb } from "./cover";

export const palette = SWATCHES.map(h => "#" + colour(h, 0.56)
  .map(v => Math.round(v).toString(16).padStart(2, "0")).join("").toUpperCase());

export function background(prefs: AmbientState["prefs"], album: Rgb): string {
  if (prefs.ground === "dark") return "#000000";
  if (prefs.ground === "light") return "#ffffff";
  return prefs.swatch || "#" + album.map(n => Math.round(n).toString(16).padStart(2, "0")).join("");
}

export function darkInk(hex: string) {
  const [r, g, b] = [1, 3, 5].map(i => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! >= 0.179;
}
