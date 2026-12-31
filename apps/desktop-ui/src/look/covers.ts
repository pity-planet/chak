/** Slots belong to plays. An empty slot stays in place until its picture arrives. */
export function orderedCovers(current: string | null, earlier: readonly (string | null)[]) {
  return [current, ...earlier].slice(0, 5);
}

type Slot = { id: number; place: number; cover: string | null };

export function cardSlots(slots: Slot[], library: readonly (string | null)[] = []) {
  const cards = slots.filter(slot => Math.abs(slot.place) <= 2).map(slot => ({ ...slot, fill: false }));
  const pictures = [...new Set([...library, ...slots.map(slot => slot.cover)].filter((url): url is string => !!url))];

  const current = cards.find(slot => slot.place === 0)?.cover;
  const others = pictures.filter(url => url !== current);
  const unused = others.filter(url => !cards.some(slot => slot.cover === url));
  if (cards.length > 1 || others.length) {
    for (const place of [1, 2, -1, -2]) {
      if (cards.some(slot => slot.place === place)) continue;
      // A stable decorative key can never replace a play that is still waiting for its image.
      const cover = unused.shift() ?? (others.length ? others[cards.length % others.length] : current) ?? null;
      cards.push({ id: -100 + place, place, cover, fill: true });
    }
  }
  return cards.sort((a, b) => a.place - b.place).map(p => ({
    ...p, layer: 10 - Math.abs(p.place)
  }));
}
