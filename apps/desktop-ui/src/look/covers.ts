/** Slots belong to plays. An empty slot stays in place until its picture arrives. */
export function orderedCovers(current: string | null, earlier: readonly (string | null)[]) {
  return [current, ...earlier].slice(0, 5);
}

export function cardSlots(slots: { id: number; place: number; cover: string | null }[]) {
  return slots.slice().sort((a,b) => a.place - b.place).map(p => ({
    ...p, layer: 10 - Math.abs(p.place)
  }));
}
