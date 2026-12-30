import { expect, test } from "vitest";
import { parse } from "svelte/compiler";
import shelf from "../Shelf.svelte?raw";

test("the music tile has separate card and transport buttons", () => {
  const start = shelf.indexOf('<div class="tile media"');
  const markup = shelf.slice(start, shelf.indexOf("</div>", start) + 6);
  const root = parse(markup, { modern: true }).fragment.nodes[0];
  if (root?.type !== "RegularElement") throw Error("Missing music tile");
  expect(root.attributes.some(a => a.type === "Attribute" && a.name === "onclick")).toBe(false);
  const buttons = root.fragment.nodes.filter(n => n.type === "RegularElement" && n.name === "button");
  expect(buttons.map(b => markup.slice(b.start, b.end))).toEqual([
    expect.stringMatching(/class="cover".*onclick=\{musicCard\}/),
    expect.stringMatching(/"song".*onclick=\{musicCard\}.*track\?\.title.*track\?\.artist/),
  ]);
  expect([...markup.matchAll(/onclick=\{\(\) => control\("([a-z_]+)"\)\}/g)].map(m => m[1]))
    .toEqual(["previous", "play_pause", "next"]);
});
