import { expect, it } from "vitest";
import type { NoteItem } from "../lib/api";
import { deletedDateLabel, deleteDaysLeft, formatNoteDate, isNewNoteKey, isNoteEmpty, noteBody, notePreview, noteTitle, sortNotes } from "./noteModel";

const note = (id: string, text: string, updatedAt: string, pinned = false): NoteItem => ({ id, text, updatedAt, pinned });

it("extracts title and second-line preview from non-empty lines", () => {
  expect(noteTitle("  첫 줄 제목\n둘째 줄 앞부분\n셋째 줄")).toBe("첫 줄 제목");
  expect(notePreview("첫 줄 제목\n\n  둘째   줄\n셋째 줄")).toBe("둘째 줄");
  expect(notePreview("제목만 있는 메모")).toBe("");
  expect(noteTitle("   \n  ")).toBe("제목 없음");
  expect(isNoteEmpty(" \n\t ")).toBe(true);
  expect(isNoteEmpty("가")).toBe(false);
});

it("builds note body while keeping optional fields omitted when unused", () => {
  expect(noteBody("안녕")).toEqual({ text: "안녕" });
  expect(noteBody("안녕", { project: "p1", pinned: true })).toEqual({ text: "안녕", project: "p1", pinned: true });
  expect(noteBody("안녕", { project: "", pinned: false })).toEqual({ text: "안녕" });
});

it("sorts pinned notes first and then by modified time descending", () => {
  const ordered = sortNotes([
    note("c", "c", "2026-12-30T10:00:00Z"),
    note("a", "a", "2026-12-20T10:00:00Z", true),
    note("b", "b", "2026-12-28T10:00:00Z", true),
    note("d", "d", "2026-12-29T10:00:00Z"),
  ]);
  expect(ordered.map((n) => n.id)).toEqual(["b", "a", "c", "d"]);
});

it("formats note dates clearly for today, yesterday, same year, and past years", () => {
  const now = new Date(2026, 11, 30, 15, 0, 0);
  expect(formatNoteDate(new Date(2026, 11, 30, 9, 5, 0).toISOString(), now)).toBe("09:05");
  expect(formatNoteDate(new Date(2026, 11, 29, 22, 10, 0).toISOString(), now)).toBe("어제");
  expect(formatNoteDate(new Date(2026, 11, 12, 8, 0, 0).toISOString(), now)).toBe("12월 12일");
  expect(formatNoteDate(new Date(2025, 4, 3, 8, 0, 0).toISOString(), now)).toBe("2025. 5. 3.");
});

it("calculates 30-day retention inside Recently Deleted", () => {
  const now = new Date("2026-12-30T00:00:00Z");
  expect(deleteDaysLeft("2026-12-29T00:00:00Z", now)).toBe(29);
  expect(deletedDateLabel("2026-12-29T00:00:00Z", now)).toBe("29일 후 삭제");
  expect(deletedDateLabel("2026-11-30T00:00:00Z", now)).toBe("오늘 삭제");
});

it("detects Ctrl+N and Cmd+N only when not composing", () => {
  expect(isNewNoteKey({ key: "n", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, isComposing: false })).toBe(true);
  expect(isNewNoteKey({ key: "N", ctrlKey: false, metaKey: true, altKey: false, shiftKey: false, isComposing: false })).toBe(true);
  expect(isNewNoteKey({ key: "n", ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, isComposing: true })).toBe(false);
  expect(isNewNoteKey({ key: "n", ctrlKey: true, metaKey: false, altKey: true, shiftKey: false, isComposing: false })).toBe(false);
});
