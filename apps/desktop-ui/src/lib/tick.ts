/** A short knock of the trackpad for every notch of something that is turned. Not faster than a finger can tell apart. */
import { call } from "./api";

let last = 0;
export function tick(strong = false) {
  const now = performance.now();
  if (now - last < 24) return;
  last = now;
  void call("touch.tick", { strong }).catch(() => {});
}
