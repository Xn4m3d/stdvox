// Panels made of pixels: one distance field, read at the centre of each cell of a grid. No smoothing, no spring.
import { createScenes } from './scenes.js';
import { openSurface } from './surface.js';

const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size, grow, fall; uniform float scale, beat, voice, tipY, mirror; uniform vec4 boxes[3]; uniform vec3 frame;
out vec4 color;
const vec3 NAVY = vec3(.027, .075, .161), PAPER = vec3(.961, .957, .941);
const float CELL = 6.;

float hash(float n) { return fract(sin(n * 127.1) * 43758.5453); }
// The ordered dither of old screens.
float dither(vec2 c) {
  ivec2 i = ivec2(mod(c, 4.));
  int m[16] = int[16](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
  return (float(m[i.y * 4 + i.x]) + .5) / 16.;
}
float box(vec2 p, vec4 b, float r) {
  vec2 h = b.zw * .5, q = abs(p - b.xy - h) - h;
  r = min(r, min(h.x, h.y)); q += r;
  return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r;
}
float panel(vec2 p, vec4 b, float shown, float falling, float loud, bool tip) {
  if (min(b.z, b.w) < 1. || shown <= 0.) return 1e3;
  float cover = (shown * 1.5 - (b.x + b.z - p.x) / b.z) * 2.;
  if (falling > 0.) {
    // Each column lets go in its own time, and thins out as it falls.
    float late = hash(floor(p.x / (CELL * 2.))) * .13, t = max(falling - late, 0.);
    float down = floor(t * t * 1500. / CELL) * CELL;
    p.y -= down;
    cover = 1.02 - down / 130.;
  }
  if (dither(floor(p / CELL)) > cover) return 1e3;
  float d = box(p, b, CELL * 2.6);
  if (tip) { vec2 t = abs(p - vec2(b.x + b.z, tipY)); d = min(d, (t.x + t.y - CELL * 3.1) * .7071); }
  if (loud > .01) {
    // The voice piles blocks on the frame, like the bars of an old hi-fi.
    float wide = CELL * 3., k = floor((p.x - b.x) / wide), x = b.x + k * wide;
    float level = abs(sin(k * 1.9 + beat * .9)) * (.45 + .55 * abs(sin(k * .47 - beat * .55)));
    float tall = floor(loud * level * 7.) * CELL;
    if (tall > 0. && k > 0. && x + wide < b.x + b.z - CELL && p.x < x + CELL * 2.) {
      float beyond = max(b.y - p.y, p.y - b.y - b.w);
      if (beyond > 0. && beyond < tall) d = min(d, -CELL * .5);
    }
  }
  return d;
}
void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale;
  if (mirror > .5) p.x = size.x - p.x;
  // The grid starts at the edge, where the line lies.
  p = vec2(size.x, 0.) + (floor((p - vec2(size.x, 0.)) / CELL) + .5) * CELL;
  float d = min(panel(p, boxes[0], grow.x, fall.x, 0., false), panel(p, boxes[1], grow.y, fall.y, voice, tipY > 0.));
  float chosen = fall.x > 0. || boxes[2].z < 1. ? 1. : box(p, boxes[2], CELL * 1.4);
  if (d > CELL) { color = vec4(0.); return; }
  vec3 c = d > 0. ? NAVY : d > -CELL ? frame : chosen < 0. ? PAPER : NAVY;
  color = vec4(c, 1.);
}`;

const CELL = 6;
const NONE = [0, 0, 0, 0];
const ratio = (t) => Math.min(Math.max(t, 0), 1);
const snap = (v) => Math.round(v / CELL) * CELL;

export function createPixel(canvas, onLost, carry) {
  const surface = openSurface(canvas, FRAGMENT, ['size', 'scale', 'grow', 'fall', 'beat', 'voice', 'tipY', 'mirror', 'boxes', 'frame'], onLost);
  if (!surface) return null;
  const { gl, at } = surface;

  /** What is on screen at this moment. Nothing slides: everything is somewhere, then somewhere else. */
  function look({ now, gone, from, ago }) {
    const t = ago('rail');
    const line = { rail: now.rail, bubble: NONE, chosen: NONE, tip: 0, grow: [1, 0], fall: [0, 0] };
    if (now.resting) {
      if (!gone || t >= 0.6) return line;
      return { rail: gone.rail, bubble: gone.bubble ?? NONE, chosen: NONE, tip: gone.tip, grow: [1, 1], fall: [Math.max(t - 0.08, 0.001), t + 0.001] };
    }
    if (t < 0.067) {
      const h = t < 0.034 ? Math.min(162, now.rail[3]) : now.rail[3];
      return { ...line, rail: [now.edge - CELL, snap(now.rail[1] + (now.rail[3] - h) / 2), CELL * 3, h] };
    }
    const hop = Math.min(Math.floor(ago('moved') / 0.033) + 1, 3) / 3;
    const step = (a, b) => snap(a + (b - a) * hop);
    const jump = (a, b) => a && b && [b[0], step(a[1], b[1]), b[2], b[3]];
    const then = from && hop < 1 ? from : now;
    // A bubble that leaves alone thins out where it was.
    const leaving = !now.bubble && gone?.bubble && ago('bubbleGone') < 0.18;
    return {
      rail: now.rail,
      bubble: jump(then.bubble, now.bubble) ?? now.bubble ?? (leaving ? gone.bubble : NONE),
      chosen: (t > 0.2 && (jump(then.chosen, now.chosen) ?? now.chosen)) || NONE,
      tip: now.tip && then.tip ? step(then.tip - CELL / 2, now.tip - CELL / 2) + CELL / 2 : now.tip,
      grow: [ratio((t - 0.05) / 0.17), leaving ? 1 - ratio(ago('bubbleGone') / 0.18) : ratio(Math.min(ago('bubble'), t - 0.17) / 0.2)],
      fall: [0, 0],
    };
  }

  return createScenes({ closes: 0.65, moves: 0.12 }, (scene) => {
    const s = look(scene);
    carry(scene.now.bubble ? s.bubble[1] - scene.now.bubble[1] : 0);
    surface.fit();
    // Twelve images a second for the voice: each block is seen rising.
    gl.uniform1f(at.beat, Math.floor(scene.clock * 12));
    gl.uniform1f(at.voice, scene.voice);
    gl.uniform1f(at.tipY, s.tip);
    gl.uniform1f(at.mirror, scene.now.left ? 1 : 0);
    gl.uniform2f(at.grow, ...s.grow);
    gl.uniform2f(at.fall, ...s.fall);
    gl.uniform4fv(at.boxes, [...s.rail, ...s.bubble, ...s.chosen]);
    gl.uniform3fv(at.frame, scene.now.resting && scene.now.waiting ? [1, 0.816, 0.541] : [0.961, 0.957, 0.941]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return false;
  });
}
