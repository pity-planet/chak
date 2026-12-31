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
    for (const c of cards.filter(c => !c.fill)) {
      if (before.has(c.id)) expect(c.place - before.get(c.id)!).toBe(delta);
      expect(c.layer === 10).toBe(c.id === now);
    }
    expect(cards.find(c => !c.place)?.cover).toBe(queue[now]);
    before = new Map(cards.filter(c => !c.fill).map(c => [c.id, c.place]));
  }
  expect([...before]).toEqual([[0, -1], [1, 0], [2, 1]]);
});

test("library art fills the fan without claiming the next song", () => {
  const one = [{ id: 7, place: 0, cover: "A" }];
  expect(cardSlots(one)).toHaveLength(1);
  const cards = cardSlots([...one, { id: 8, place: 1, cover: "Q" }], ["B","C","D"]);
  expect(cards.map(c => c.place)).toEqual([-2,-1,0,1,2]);
  expect(cards[3]).toMatchObject({ cover:"Q", fill:false });
  expect(cards[4]).toMatchObject({ cover:"B", fill:true });
});
