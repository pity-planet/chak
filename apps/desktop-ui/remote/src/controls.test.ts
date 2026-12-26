import { expect, it, vi } from "vitest";
import { dragQueue, problem } from "./controls";

it("keeps only the last level during a drag", async () => {
  vi.useFakeTimers();
  try {
    const send = vi.fn(async (_level: number) => {});
    const queue = dragQueue(send, 50);
    queue.put(1); queue.put(2); queue.put(3);
    await vi.advanceTimersByTimeAsync(51);
    expect(send.mock.calls).toEqual([[1], [3]]);
  } finally { vi.useRealTimers(); }
});

it("leaves no trailing send or timer when hidden", async () => {
  vi.useFakeTimers();
  try {
    const send = vi.fn(async (_level: number) => {});
    const queue = dragQueue(send, 50);
    queue.put(1); queue.put(2);
    await Promise.resolve();
    queue.cancel();
    expect(vi.getTimerCount()).toBe(0);
    await vi.advanceTimersByTimeAsync(100);
    expect(send).toHaveBeenCalledTimes(1);
  } finally { vi.useRealTimers(); }
});

it("distinguishes invalid codes from expired invitations", () => {
  expect(problem("이 QR 코드는 Operating Layer의 연결 코드가 아닙니다.")).toContain("잘못된");
  expect(problem("연결 코드가 만료되었거나 이미 사용되었습니다.")).toContain("새 연결");
  expect(problem("카메라 권한")).toBe("카메라 권한");
});
