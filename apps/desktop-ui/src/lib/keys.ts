/** Turns a key press into the accelerator text the host parses, or null while only modifiers are held. */
export function toAccelerator(e: Pick<KeyboardEvent, "code" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey">): string | null {
  const key = /^Key([A-Z])$/.exec(e.code)?.[1] ?? /^Digit(\d)$/.exec(e.code)?.[1] ?? (NAMED.has(e.code) || /^F\d{1,2}$/.test(e.code) ? e.code : null);
  if (!key) return null;
  const mods = [e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  return [...mods, key].join("+");
}

const NAMED = new Set(["Space", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown", "Comma", "Period", "Slash", "Semicolon", "Minus", "Equal"]);

const MAC: Record<string, string> = { Control: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘" };
const WIN: Record<string, string> = { Control: "Ctrl", Alt: "Alt", Shift: "Shift", Super: "Win" };
const NAMES: Record<string, string> = { Space: "스페이스", ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Home: "↖", End: "↘", PageUp: "⇞", PageDown: "⇟", Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Minus: "-", Equal: "=" };

export function keyCaps(accelerator: string, os: string): string[] {
  const mods = os === "macOS" ? MAC : WIN;
  return accelerator.split("+").map((k) => mods[k] ?? NAMES[k] ?? k);
}
