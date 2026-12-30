// The logo on paper: plain shapes without a frame, on a soft shadow. The line at the edge splits into the bars of the
// logo's wave, which weld into panels; the bubble ends in a chevron that fits a notch of the list.
import { createScenes } from './scenes.js';
import { box4, openSurface, still } from './surface.js';

const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size; uniform float scale, time, voice, tipY, rest, mirror; uniform vec2 loose; uniform vec4 boxes[3]; uniform vec3 restColor;
out vec4 color;
const vec3 INK = vec3(.027, .075, .161), PAPER = vec3(.961, .957, .941);
const float SOFT = 2.5, CUT = 8.;

float rounded(vec2 q, float r) { q += r; return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r; }
// Two opposite corners cut at the angle of the chevron, then all of them softened.
float box(vec2 p, vec4 b, float r) {
  vec2 h = b.zw * .5, c = p - b.xy - h, q = abs(c) - h + SOFT;
  r = min(r, min(h.x, h.y));
  float d = rounded(q - SOFT, SOFT);
  return c.x * c.y > 0. ? max(d, (q.x + q.y - SOFT * 2. + r) * .7071) : d;
}
// One bar of the wave per column, and its neighbours for exact edges.
float bars(vec2 p, vec4 b, float apart) {
  const float STEP = 8.;
  float d = 1e3, i = clamp(floor((p.x - b.x) / STEP), 0., max(floor(b.z / STEP - .5), 0.));
  for (float k = i - 1.; k <= i + 1.; k++) {
    float x = b.x + (k + .5) * STEP;
    if (k < 0. || x > b.x + b.z) continue;
    float beat = .5 + .5 * sin(k * .55 - time * 9.) * cos(k * .17 + time * 3.1);
    float tall = b.w * .5 * mix(1., .25 + .75 * beat, apart);
    d = min(d, rounded(abs(p - vec2(x, b.y + b.w * .5)) - vec2(min(b.z * .5, STEP * .5 - 1.6 * apart), tall), 3.));
  }
  return d;
}
float panel(vec2 p, vec4 b, float free) {
  if (min(b.z, b.w) < 1.) return 1e3;
  float d = box(p, b, CUT);
  return free > .002 ? mix(d, bars(p, b, free), smoothstep(0., .6, free)) : d;
}
// The voice lifts the top and the bottom in a smooth wave, which fades towards both ends.
vec4 swell(vec2 p, vec4 b, float tall, float late) {
  float x = p.x - b.x, ends = smoothstep(CUT, CUT + 50., x) * smoothstep(CUT, CUT + 50., b.z - x);
  float o = voice * tall * ends * (.5 + .5 * sin(x * .052 - time * 7. + late) * cos(x * .019 + time * 2.6));
  return vec4(b.x, b.y - o, b.z, b.w + o * 2.);
}
float diamond(vec2 p, float x, float r) { vec2 t = abs(p - vec2(x, tipY)); return (t.x + t.y - r) * .7071; }
vec4 over(vec4 a, vec4 b) { return a + b * (1. - a.a); }
float fill(float d) { return clamp(.5 - d * scale, 0., 1.); }

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale;
  if (mirror > .5) p.x = size.x - p.x;
  vec3 sheet = mix(PAPER, restColor, rest);
  float rail = panel(p, boxes[0], loose.x), bubble = panel(p, swell(p, boxes[1], 9., 0.), loose.y), echo = 1e3;
  if (boxes[1].z > 40. && tipY > 0.) {
    // The bubble ends in a point, and the list opens a notch to receive it.
    bubble = min(bubble, diamond(p, boxes[1].x + boxes[1].z, 13.) + loose.y * 24.);
    rail = max(rail, -diamond(p, boxes[0].x, 13. * (1. - min(loose.x * 2., 1.))));
  }
  if (voice > .01) echo = max(panel(p, swell(p, boxes[1], 19., 1.1), loose.y), 0.);
  float d = min(rail, bubble);
  if (d > 80.) { color = vec4(0.); return; }
  float chosen = max(boxes[2].z < 1. ? 1e3 : box(p, boxes[2], 0.), rail);
  vec4 c = vec4(mix(sheet, INK, fill(chosen)), 1.) * fill(d);
  c = over(c, vec4(sheet, 1.) * fill(echo) * .45);
  c = over(c, vec4(INK, 1.) * fill(d - 1.) * .3);
  float far = max(d, 0.);
  color = over(c, vec4(INK, 1.) * (.2 * exp(-far / 5.) + .12 * exp(-far / 16.)));
}`;

// Fifteen springs: rail, bubble, chosen row, tip, how loose the rail and the bubble are.
const LOOSE = 13;

export function createWave(canvas, onLost, carry) {
  const surface = openSurface(canvas, FRAGMENT, ['size', 'scale', 'time', 'voice', 'tipY', 'rest', 'mirror', 'loose', 'boxes', 'restColor'], onLost);
  if (!surface) return null;
  const { gl, at } = surface;
  let v = null;
  let speed = [];

  /** Where everything heads for at this moment. */
  function aim({ now, gone, ago }) {
    const t = ago('rail');
    if (now.resting) {
      const then = gone ?? now;
      const rail = t < 0.2 ? then.rail : now.rail;
      const bubble = t < 0.09 && then.bubble ? then.bubble : now.folded;
      return [...rail, ...bubble, ...(t < 0.09 && then.chosen ? then.chosen : now.nowhere), now.folded[1], t < 0.09 ? 0.6 : t < 0.32 ? 1 : 0, 1];
    }
    // The list first, then the bubble, unless the list was already there.
    const b = now.bubble ? Math.min(ago('bubble'), t - 0.15) : -1;
    const rail = t < 0.05 ? [now.edge, now.rail[1], 12, now.rail[3]] : now.rail;
    const railLoose = t < 0.05 ? 0.6 : t < 0.15 ? 1 : t < 0.23 ? 0.4 : t < 0.3 ? 0.12 : 0;
    const bubbleLoose = b < 0.08 ? 1 : b < 0.15 ? 0.45 : 0;
    return [...rail, ...(b < 0 ? now.folded : now.bubble), ...(t > 0.15 && now.chosen ? now.chosen : now.nowhere), now.tip || v?.[12] || 0, railLoose, bubbleLoose];
  }

  return createScenes({ closes: 0.6, moves: 0 }, (scene) => {
    const to = aim(scene);
    let moving = false;
    if (!v || still.matches) { v = [...to]; speed = to.map(() => 0); }
    for (let left = scene.dt; left > 0; left -= 0.004) {
      const dt = Math.min(left, 0.004);
      v.forEach((x, i) => {
        // Coming apart and welding again never bounces.
        const [pull, drag] = i >= LOOSE ? [900, 60] : [430, 34];
        speed[i] += (pull * (to[i] - x) - drag * speed[i]) * dt;
        v[i] = x + speed[i] * dt;
      });
    }
    v.forEach((x, i) => {
      const near = i >= LOOSE ? 0.004 : 0.05;
      if (Math.abs(x - to[i]) > near || Math.abs(speed[i]) > near * 5) moving = true;
      else { v[i] = to[i]; speed[i] = 0; }
    });
    carry(scene.now.bubble ? v[5] - scene.now.bubble[1] : 0);
    surface.fit();
    gl.uniform1f(at.time, scene.clock);
    gl.uniform1f(at.voice, scene.voice);
    gl.uniform1f(at.tipY, scene.now.tip ? v[12] : 0);
    gl.uniform1f(at.rest, scene.now.resting ? Math.min(scene.ago('rail') / 0.3, 1) : 0);
    gl.uniform1f(at.mirror, scene.now.left ? 1 : 0);
    gl.uniform2f(at.loose, Math.max(v[LOOSE], 0), Math.max(v[LOOSE + 1], 0));
    gl.uniform4fv(at.boxes, [...box4(v), ...box4(v, 4), ...box4(v, 8)]);
    gl.uniform3fv(at.restColor, scene.now.waiting ? [1, 0.78, 0.44] : [0.961, 0.957, 0.941]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return moving;
  });
}
