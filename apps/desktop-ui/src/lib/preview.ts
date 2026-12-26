import { call } from "./api";

/** On the text that would go to an AI. The host sends nothing that has not been on screen, and nothing whose preview was
 *  put away again. */
export const preview = (ticket: number) => (text: HTMLElement) => {
  const tell = (on: boolean) => void call("ai.shown", { ticket, on }).catch(() => {});
  const look = new IntersectionObserver((all) => {
    if (!all.some((entry) => entry.isIntersecting)) return;
    look.disconnect();
    tell(true);
  });
  look.observe(text);
  return () => { look.disconnect(); tell(false); };
};
