/** Coalesce a drag without leaving a trailing command on another computer. */
export function dragQueue<T>(send: (value: T) => Promise<void>, gap: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: { value: T } | undefined;
  let busy = false;
  let next = 0;
  async function flush() {
    if (busy || !pending) return;
    const delay = next - performance.now();
    if (delay > 0) {
      timer = setTimeout(flush, delay);
      return;
    }
    const { value } = pending;
    pending = undefined;
    busy = true;
    next = performance.now() + gap;
    try { await send(value); }
    finally { busy = false; void flush(); }
  }
  return {
    put(value: T) { pending = { value }; clearTimeout(timer); void flush(); },
    cancel() { clearTimeout(timer); pending = undefined; },
  };
}

export function problem(message: string) {
  if (message.includes("연결 코드가 아닙니다")) return "잘못된 연결 코드입니다. 다시 확인하세요.";
  if (message.includes("연결 코드가 만료")) return "만료된 코드입니다. 컴퓨터에서 새 연결 코드를 만드세요.";
  return message;
}
