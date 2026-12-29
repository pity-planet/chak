/** Our own dot-matrix figures, ten rows high. For numbers only; words stay in the system font. */
const RAW: Record<string, string> = {
  "0": ".####. #....# #....# #....# #....# #....# #....# #....# #....# .####.",
  "1": "..# .## #.# ..# ..# ..# ..# ..# ..# ..#",
  "2": ".####. #....# .....# .....# ....#. ...#.. ..#... .#.... #..... ######",
  "3": ".####. #....# .....# .....# ..###. .....# .....# .....# #....# .####.",
  "4": "....#. ...##. ..#.#. .#..#. #...#. #...#. ###### ....#. ....#. ....#.",
  "5": "###### #..... #..... #####. .....# .....# .....# .....# #....# .####.",
  "6": ".####. #....# #..... #..... #####. #....# #....# #....# #....# .####.",
  "7": "###### .....# ....#. ....#. ...#.. ...#.. ..#... ..#... .#.... .#....",
  "8": ".####. #....# #....# #....# .####. #....# #....# #....# #....# .####.",
  "9": ".####. #....# #....# #....# #....# .##### .....# .....# #....# .####.",
  D: "####.. #...#. #....# #....# #....# #....# #....# #....# #...#. ####..",
  ":": ". . . # . . # . . .",
  ".": ". . . . . . . . . #",
  "-": "... ... ... ... ### ... ... ... ... ...",
  "+": "..... ..... ..#.. ..#.. ##### ..#.. ..#.. ..... ..... .....",
  "°": ".#. #.# .#. ... ... ... ... ... ... ...",
  "–": "..... ..... ..... ..... ##### ..... ..... ..... ..... .....",
  " ": ".. .. .. .. .. .. .. .. .. ..",
};
export const ROWS = 10;

/** The places of all dots of a text, column and row, and how many columns it takes. */
export function grid(text: string): { on: [number, number][]; columns: number } {
  const on: [number, number][] = [];
  let x = 0;
  for (const c of text) {
    const rows = RAW[c]?.split(" ");
    if (!rows) continue;
    rows.forEach((row, y) => [...row].forEach((d, i) => { if (d === "#") on.push([x + i, y]); }));
    x += (rows[0]?.length ?? 0) + 2;
  }
  return { on, columns: Math.max(1, x - 2) };
}

/** One path of round dots for the text, and how many columns it takes. Unknown letters are left out. */
export function dots(text: string): { path: string; columns: number } {
  const { on, columns } = grid(text);
  return { path: on.map(([x, y]) => `M${x + 0.5} ${y + 0.5}h0`).join(""), columns };
}

/** Five rows high, for a number that has only a little room. */
const SMALL = ["### #.# #.# #.# ###", ".#. ##. .#. .#. ###", "### ..# ### #.. ###", "### ..# ### ..# ###", "#.# #.# ### ..# ..#", "### #.. ### ..# ###", "### #.. ### #.# ###", "### ..# ..# ..# ..#", "### #.# ### #.# ###", "### #.# ### ..# ###"];
/** A share in small dots, with its sign. */
export function small(digits: string): { path: string; columns: number } {
  const all = [...[...digits].map((d) => SMALL[Number(d)] ?? ""), "#.# ..# .#. #.. #.#"].map((g) => g.split(" "));
  const path = all.flatMap((rows, i) => rows.flatMap((row, y) => [...row].flatMap((d, x) => (d === "#" ? [`M${i * 4 + x + 0.5} ${y + 0.5}h0`] : [])))).join("");
  return { path, columns: all.length * 4 - 1 };
}
