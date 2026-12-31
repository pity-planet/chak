import { expect, test } from "vitest";
import { cardSlots, orderedCovers } from "./covers";

test("a delayed cover does not move the preceding play to the front", () => {
  expect(orderedCovers(null, ["B", "A"])).toEqual([null, "B", "A"]);
  expect(orderedCovers("A", ["B", "A"])).toEqual(["A", "B", "A"]);
  expect(orderedCovers("A", ["A"])).toEqual(["A", "A"]);
});

test("A B C B slides left, left, right even before the picture arrives", () => {
  const queue = ["A", "B", "C"];
  let before = new Map<number, number>();
  for (const [now, delta] of [[0, 0], [1, -1], [2, -1], [1, 1]] as const) {
    const cards = cardSlots(queue.slice(0, before.size === 3 ? 3 : now + 1).map((cover, id) =>
      ({ id, place: id - now, cover: id === 1 && now === 2 ? null : cover })));
    for (const c of cards) {
      if (before.has(c.id)) expect(c.place - before.get(c.id)!).toBe(delta);
      expect(c.layer === 10).toBe(c.id === now);
    }
    expect(cards.find(c => !c.place)?.cover).toBe(queue[now]);
    before = new Map(cards.map(c => [c.id, c.place]));
  }
  expect([...before]).toEqual([[0, -1], [1, 0], [2, 1]]);
});
