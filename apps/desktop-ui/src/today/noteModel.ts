import type { NoteItem } from "../lib/api";

export const NOTE_KEEP_DAYS = 30;
const DAY_MS = 86_400_000;

/** Non-empty trimmed lines of a note. */
function linesOf(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

export function isNoteEmpty(text: string): boolean {
  return text.trim().length === 0;
}

export function noteTitle(text: string): string {
  return linesOf(text)[0] ?? "제목 없음";
}

/** First non-empty line after the title, collapsed to one line. */
export function notePreview(text: string): string {
  return (linesOf(text)[1] ?? "").replace(/\s+/g, " ");
}

/** Matches the stored payload shape while keeping immutable metadata out of `body`. */
export function noteBody(text: string, options: { project?: string | undefined; pinned?: boolean | undefined } = {}): Record<string, unknown> {
  const out: Record<string, unknown> = { text };
  if (options.project) out["project"] = options.project;
  if (options.pinned) out["pinned"] = true;
  return out;
}

function sameLocalDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

function timeMs(iso: string): number {
  const parsed = Date.parse(iso);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** Pinned first, then most recently edited, then stable id order. */
export function sortNotes(list: readonly NoteItem[]): NoteItem[] {
  return [...list].sort((a, b) => {
    const pinDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
    if (pinDiff !== 0) return pinDiff;
    const dateDiff = timeMs(b.updatedAt) - timeMs(a.updatedAt);
    if (dateDiff !== 0) return dateDiff;
    return a.id.localeCompare(b.id);
  });
}

export function formatNoteDate(iso: string, now: Date = new Date()): string {
  const ms = timeMs(iso);
  if (!ms) return "";
  const d = new Date(ms);
  if (sameLocalDay(d, now)) {
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (sameLocalDay(d, yesterday)) return "어제";
  if (d.getFullYear() === now.getFullYear()) {
    return `${d.getMonth() + 1}월 ${d.getDate()}일`;
  }
  return `${d.getFullYear()}. ${d.getMonth() + 1}. ${d.getDate()}.`;
}

/** Remaining retention days inside the 30-day Recently Deleted window. */
export function deleteDaysLeft(deletedAt: string | undefined, now: Date = new Date()): number {
  if (!deletedAt) return NOTE_KEEP_DAYS;
  const ms = timeMs(deletedAt);
  if (!ms) return NOTE_KEEP_DAYS;
  const elapsed = Math.max(0, now.getTime() - ms);
  return Math.max(0, Math.min(NOTE_KEEP_DAYS, Math.ceil((NOTE_KEEP_DAYS * DAY_MS - elapsed) / DAY_MS)));
}

export function deletedDateLabel(deletedAt: string | undefined, now: Date = new Date()): string {
  const left = deleteDaysLeft(deletedAt, now);
  return left <= 0 ? "오늘 삭제" : `${left}일 후 삭제`;
}

export function isNewNoteKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "isComposing">): boolean {
  return !e.isComposing && !e.altKey && !e.shiftKey && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n";
}

export function newNoteShortcutLabel(isMac: boolean): string {
  return isMac ? "⌘N" : "Ctrl+N";
}
