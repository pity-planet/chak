/** Where an arrow key leads in a grid that is read line by line. At the ends it goes on at the other side. */
export function step(at: number, key: string, columns: number, count: number): number | null {
  if (key === "ArrowRight") return (at + 1) % count;
  if (key === "ArrowLeft") return (at - 1 + count) % count;
  const rows = Math.ceil(count / columns), by = { ArrowDown: 1, ArrowUp: -1 }[key];
  if (!by) return key === "Home" ? 0 : key === "End" ? count - 1 : null;
  const column = at % columns;
  let row = Math.floor(at / columns);
  // A last line that is not full has a gap to step over.
  do row = (row + by + rows) % rows; while (row * columns + column >= count);
  return row * columns + column;
}
