/**
 * The light of the app (light.ts) as it looks through glass: a slow band of it on black, in front of it upright ribs that
 * bend what is behind them, and one pane of plain frosted glass that carries the words. A small WebGL picture that is
 * enlarged; the fine lines and the grain lie over it as still layers of the page.
 */
import { ladder, type Hue } from "./light";
import type { Pulse } from "./pulse";

/** Ribs across the screen, and points of the picture to each. */
export const RIBS = 46;
const POINTS = 12;

const VERTEX = "attribute vec2 at; void main() { gl_Position = vec4(at, 0.0, 1.0); }";
const FRAGMENT = `
precision highp float;
uniform vec2 size;
uniform float phase, beat, ribs, two;
uniform vec4 level, pane;
uniform float round;
uniform sampler2D ladder;

// One band of light along a wave, thinner and dimmer in places.
float band(vec2 p, float mid, float swing, float wide, float way) {
  float y = mid + swing * sin(p.x * 1.45 + phase * 0.31 * way) + swing * 0.45 * sin(p.x * 3.2 - phase * 0.23 + way);
  float d = (p.y - y) / (wide * (0.78 + 0.3 * sin(p.x * 1.1 - phase * 0.17 * way)));
  return pow(max(0.0, 1.0 - d * d), 1.7);
}
// How strong the light is at a point: x goes over the width of the screen, y down from 0 to 1.
float field(vec2 p) {
  float f = (0.56 + 0.3 * level.x + 0.12 * beat) * band(p, 0.44, 0.13, 0.27 + 0.1 * level.x + 0.03 * beat, 1.0);
  f += (0.12 + 0.34 * level.y) * band(p, 0.36, 0.2, 0.13 + 0.07 * level.z, -1.0);
  f += 0.2 * band(p, 0.52, 0.05, 0.62, 0.4);
  // Quieter where the menu bar, the figure and the Dock are, and nowhere black.
  return 0.17 + 0.83 * f * smoothstep(-0.2, 0.16, p.y) * (1.0 - 0.6 * smoothstep(0.62, 1.0, p.y));
}
vec3 colour(float f, float side) {
  float x = clamp(f, 0.0, 0.94) * (255.0 / 256.0) + 0.5 / 256.0;
  return mix(texture2D(ladder, vec2(x, 0.25)).rgb, texture2D(ladder, vec2(x, 0.75)).rgb, side);
}
void main() {
  float wide = size.x / size.y;
  vec2 p = vec2(gl_FragCoord.x / size.y, 1.0 - gl_FragCoord.y / size.y);
  float side = two * smoothstep(0.35, 0.8, p.x / wide + 0.12 * sin(phase * 0.11));

  // How far inside the pane, in heights of the screen; negative is inside.
  vec2 q = abs(p - pane.xy) - pane.zw + round;
  float d = pane.z > 0.0 ? length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - round : 1.0;

  // The pane throws a shade on the glass around it: less light, so that it gets deeper and not grey.
  float shade = 1.0 - 0.5 * exp(-max(d, 0.0) * 24.0);

  float f, shine = 0.0;
  if (ribs > 0.0) {
    float n = p.x / wide * ribs, s = fract(n) * 2.0 - 1.0;
    // Every rib shows a wider piece of what is behind it than it covers, so the light breaks from rib to rib.
    vec2 bent = vec2((floor(n) + 0.5) / ribs * wide + s * (0.055 + 0.05 * s * s), p.y + 0.014 * s);
    f = field(bent) * (0.7 + 0.34 * cos((s + 0.3) * 1.25));
    // A soft line of light at the left edge of a rib, shade at the right one.
    shine = pow(max(0.0, -s), 7.0) * (0.3 + 0.55 * level.w + 0.2 * beat);
    f *= 1.0 - 0.42 * pow(max(0.0, s), 5.0);
  } else {
    f = field(p) * 0.86;
  }
  // Where two hues meet it is darker, since between them there would only be grey.
  float seam = 1.0 - 1.9 * side * (1.0 - side);
  f *= shade * seam;
  vec3 seen = colour(f, side) + colour(min(0.94, f + 0.24), side) * shine * smoothstep(0.02, 0.4, f);

  // Inside it the ribs are gone and the light is spread out, as behind frost.
  float spread = 0.25 * (field(p + vec2(0.07, 0.03)) + field(p - vec2(0.07, 0.03)) + field(p + vec2(-0.05, 0.08)) + field(p - vec2(-0.05, 0.08)));
  vec3 frost = colour(0.16 + 0.44 * spread * seam, side) * 0.62 + 0.035;
  frost += 0.05 * smoothstep(0.05, 0.0, -d) * (1.0 - smoothstep(-pane.w, pane.w, p.y - pane.y));
  seen = mix(seen, frost, smoothstep(0.002, -0.002, d));

  // So little noise that only the steps between two shades go away.
  float grain = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
  gl_FragColor = vec4(seen + grain / 128.0, 1.0);
}`;

export interface Box { x: number; y: number; w: number; h: number; round: number }
const NAMES = ["size", "phase", "beat", "ribs", "two", "level", "pane", "round", "ladder"] as const;

export class Glass {
  private readonly gl: WebGLRenderingContext;
  private readonly at = {} as Record<(typeof NAMES)[number], WebGLUniformLocation | null>;
  private ribs = 0;

  /** Throws where there is no WebGL. */
  constructor(readonly canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl", { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: "low-power" });
    if (!gl) throw new Error("no WebGL");
    this.gl = gl;
    const program = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
      const part = gl.createShader(kind);
      if (!part) throw new Error("no shader");
      gl.shaderSource(part, text);
      gl.compileShader(part);
      gl.attachShader(program, part);
      gl.deleteShader(part);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) { this.free(); throw new Error("no program"); }
    gl.useProgram(program);
    for (const n of NAMES) this.at[n] = gl.getUniformLocation(program, n);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    // One triangle that covers everything.
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const corner = gl.getAttribLocation(program, "at");
    gl.enableVertexAttribArray(corner);
    gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    for (const [what, how] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]] as const) gl.texParameteri(gl.TEXTURE_2D, what, how);
    this.hues("rose", null);
  }
  /** The hue of the light, and a second one at the right side if there is one. */
  hues(hue: Hue, side: Hue | null) {
    const { gl } = this, both = new Uint32Array(512);
    both.set(ladder(hue));
    both.set(ladder(side ?? hue), 256);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 256, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(both.buffer));
    gl.uniform1f(this.at.two, side ? 1 : 0);
  }
  /** The shape of the screen, whether there are ribs, and where the pane is, in the same measure. */
  shape(w: number, h: number, ribbed: boolean, pane: Box | null) {
    const { gl, canvas } = this;
    this.ribs = ribbed ? RIBS : 0;
    const across = ribbed ? RIBS * POINTS : 360, down = Math.max(1, Math.round((across * h) / w));
    if (canvas.width !== across || canvas.height !== down) [canvas.width, canvas.height] = [across, down];
    gl.viewport(0, 0, across, down);
    gl.uniform2f(this.at.size, across, down);
    gl.uniform1f(this.at.ribs, this.ribs);
    gl.uniform4f(this.at.pane, pane ? (pane.x + pane.w / 2) / h : 0, pane ? (pane.y + pane.h / 2) / h : 0, pane ? pane.w / 2 / h : 0, pane ? pane.h / 2 / h : 0);
    gl.uniform1f(this.at.round, pane ? pane.round / h : 0);
  }
  draw({ level, phase }: Pulse) {
    const { gl, at } = this;
    gl.uniform1f(at.phase, phase);
    gl.uniform4f(at.level, level[0]!, level[1]!, level[2]!, level[3]!);
    gl.uniform1f(at.beat, level[4]!);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  /** Contexts are few, so it is given back at once and not when the page is tidied up. */
  free() { this.gl.getExtension("WEBGL_lose_context")?.loseContext(); }
}
