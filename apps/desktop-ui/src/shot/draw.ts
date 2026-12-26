export type Point = { x: number; y: number };
export type Box = Point & { w: number; h: number };
export type Mark = {
  kind: "pen" | "arrow" | "rect" | "marker" | "letter" | "grid";
  points: Point[];
  color: string;
  size: number;
  text?: string;
};
export type Frame = { marks: Mark[]; crop: Box };

export class History {
  past: Frame[] = [];
  future: Frame[] = [];
  constructor(public now: Frame) {}
  push(next: Frame) {
    this.past.push(this.now);
    this.now = next;
    this.future = [];
  }
  undo() { this.step(this.past, this.future); }
  redo() { this.step(this.future, this.past); }
  private step(from: Frame[], to: Frame[]) {
    const next = from.pop();
    if (next) { to.push(this.now); this.now = next; }
  }
}

export function cropBox(a: Point, b: Point, limit: Box, min = 8): Box {
  function axis(i: number, j: number, start: number, len: number) {
    const end = start + len;
    const lo = Math.max(start, Math.min(end - min, Math.round(Math.min(i, j))));
    return [lo, Math.min(end, Math.max(lo + min, Math.round(Math.max(i, j)))) - lo] as const;
  }
  const [x,w] = axis(a.x,b.x,limit.x,limit.w);
  const [y,h] = axis(a.y,b.y,limit.y,limit.h);
  return { x,y,w,h };
}

export function head(a: Point, b: Point, size: number) {
  const angle = Math.atan2(b.y-a.y,b.x-a.x);
  const len = Math.min(size * 4, Math.hypot(b.x-a.x,b.y-a.y));
  return [-0.55,0.55].map(d => ({ x:b.x-len*Math.cos(angle+d), y:b.y-len*Math.sin(angle+d) }));
}

export function move(m: Mark, dx: number, dy: number): Mark {
  return { ...m, points:m.points.map(p => ({ x:p.x+dx, y:p.y+dy })) };
}

export function bounds(m: Mark): Box {
  let x = Infinity, y = Infinity, r = -Infinity, bottom = -Infinity;
  for (const p of m.points) {
    x = Math.min(x,p.x); y = Math.min(y,p.y);
    r = Math.max(r,p.x); bottom = Math.max(bottom,p.y);
  }
  return { x,y,w:r-x,h:bottom-y };
}

function near(p: Point, a: Point, b: Point, radius: number) {
  const x = b.x-a.x, y = b.y-a.y;
  const t = Math.max(0,Math.min(1,((p.x-a.x)*x+(p.y-a.y)*y)/(x*x+y*y || 1)));
  return Math.hypot(p.x-a.x-t*x,p.y-a.y-t*y) <= radius;
}

export function hit(marks: Mark[], p: Point, pad = 4) {
  for (let i = marks.length-1; i >= 0; i--) {
    const m = marks[i]!, pts = m.points, r = pad+m.size/2;
    if (m.kind === "arrow" || m.kind === "pen" || m.kind === "marker") {
      if (pts.some((q,j) => near(p,pts[j-1] ?? q,q,r))) return i;
      if (m.kind === "arrow" && head(pts[0]!,pts[1]!,m.size).some(q => near(p,q,pts[1]!,r))) return i;
    } else {
      const { x,y,w,h } = bounds(m);
      const d = Math.min(p.x-x,p.y-y,x+w-p.x,y+h-p.y);
      if (d >= -r && (m.kind !== "rect" || d <= r)) return i;
    }
  }
  return -1;
}

export function average(data: Uint8ClampedArray, stride: number, x: number, y: number, w: number, h: number) {
  let r = 0, g = 0, b = 0;
  for (let j=y; j<y+h; j++) for (let i=x; i<x+w; i++) {
    const k = 4*(j*stride+i);
    r += data[k]!; g += data[k+1]!; b += data[k+2]!;
  }
  return [r,g,b].map(v => Math.round(v/(w*h)));
}

type Context = CanvasRenderingContext2D;
function mosaic(ctx: Context, image: HTMLImageElement, m: Mark) {
  const cell = Math.max(12,Math.round(m.size*3));
  const box = cropBox(m.points[0]!,m.points[1]!,{ x:0,y:0,w:image.naturalWidth,h:image.naturalHeight },cell);
  const { x,y,w,h } = box;
  const tile = document.createElement("canvas");
  tile.width = w; tile.height = h;
  const c = tile.getContext("2d")!;
  c.drawImage(image,-x,-y);
  const { data } = c.getImageData(0,0,w,h);
  // Merge the remainder into the last cell.
  for (let j=0; j<h;) {
    const dh = h-j < 2*cell ? h-j : cell;
    for (let i=0; i<w;) {
      const dw = w-i < 2*cell ? w-i : cell;
      c.fillStyle = 'rgb('+average(data,w,i,j,dw,dh).join(',')+')';
      c.fillRect(i,j,dw,dh);
      i += dw;
    }
    j += dh;
  }
  ctx.drawImage(tile,x,y);
}

export function ink(c: Context, image: HTMLImageElement, m: Mark) {
  const pts = m.points, a = pts[0]!, b = pts.at(-1)!;
  c.save();
  c.lineCap = c.lineJoin = "round";
  c.strokeStyle = c.fillStyle = m.color;
  c.lineWidth = m.size;
  c.beginPath();
  c.moveTo(a.x,a.y);
  switch (m.kind) {
    case "grid": mosaic(c,image,m); break;
    case "letter":
      c.font = font(m.size);
      c.textBaseline = "top";
      c.fillText(m.text ?? "",a.x,a.y);
      break;
    case "rect": c.strokeRect(a.x,a.y,b.x-a.x,b.y-a.y); break;
    case "arrow":
      c.lineTo(b.x,b.y);
      for (const p of head(a,b,m.size)) { c.moveTo(b.x,b.y); c.lineTo(p.x,p.y); }
      c.stroke();
      break;
    default:
      if (m.kind === "marker") { c.globalCompositeOperation = "multiply"; c.globalAlpha = 0.4; }
      for (let i=1; i<pts.length; i++) {
        const p = pts[i-1]!, q = pts[i]!;
        c.quadraticCurveTo(p.x,p.y,(p.x+q.x)/2,(p.y+q.y)/2);
      }
      c.lineTo(b.x,b.y);
      c.stroke();
  }
  c.restore();
}

export const font = (size: number) => `600 ${size}px system-ui`;
export function paint(ctx: Context, image: HTMLImageElement, marks: Mark[], crop: Box) {
  ctx.save();
  ctx.translate(-crop.x,-crop.y);
  ctx.drawImage(image,0,0);
  for (const m of marks) ink(ctx,image,m);
  ctx.restore();
}
