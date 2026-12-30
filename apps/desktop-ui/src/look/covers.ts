/** Slots belong to plays. An empty slot stays in place until its picture arrives. */
export function orderedCovers(current: string | null, earlier: readonly (string | null)[]) {
  return [current, ...earlier].slice(0, 5);
}
