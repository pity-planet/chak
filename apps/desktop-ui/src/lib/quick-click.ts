/**
 * WKWebView lets the input method look at a mouse press before the page sees it, but not at the release. With a text
 * field focused and a Korean input method active, a quick tap therefore arrives as "up, down" and never becomes a
 * click. This turns exactly that order, on the same control, into the click the user made.
 */
export function repairQuickClicks(root: Document | HTMLElement = document): () => void {
  const LIMIT_MS = 400;
  let pressed = false;
  let early: { control: HTMLElement; at: number } | null = null;

  const controlOf = (e: Event) => (e.target instanceof Element ? e.target.closest<HTMLElement>("button, summary, [role=button]") : null);
  const primary = (e: PointerEvent) => e.isPrimary && e.button === 0;

  const onUp = (e: Event) => {
    if (!primary(e as PointerEvent)) return;
    const control = controlOf(e);
    early = !pressed && control ? { control, at: e.timeStamp } : null;
    pressed = false;
  };
  const onDown = (e: Event) => {
    if (!primary(e as PointerEvent)) return;
    const hit = early;
    early = null;
    if (hit && controlOf(e) === hit.control && e.timeStamp - hit.at < LIMIT_MS) hit.control.click();
    else pressed = true;
  };
  const onCancel = () => {
    pressed = false;
    early = null;
  };
  root.addEventListener("pointerup", onUp, true);
  root.addEventListener("pointerdown", onDown, true);
  root.addEventListener("pointercancel", onCancel, true);
  return () => {
    root.removeEventListener("pointerup", onUp, true);
    root.removeEventListener("pointerdown", onDown, true);
    root.removeEventListener("pointercancel", onCancel, true);
  };
}
