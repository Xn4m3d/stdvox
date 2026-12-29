// Liquid glass, drawn with WebGL over a picture of what is behind the window: blur, bent light near the rim,
// reflections. The two shapes are one distance field, so they part and merge like drops.

const VERTEX = `#version 300 es
in vec2 at; void main(){ gl_Position = vec4(at, 0., 1.); }`;

const FRAGMENT = `#version 300 es
precision highp float;
uniform vec2 size; uniform float scale; uniform vec4 boxes[2]; uniform float radii[2];
uniform float rest; uniform vec3 restColor; uniform float ready, time, voice; uniform int kind; uniform sampler2D behind;
out vec4 color;

const vec3 INK = vec3(.055, .07, .098);

float box(vec2 p, vec4 b, float r) {
  vec2 h = b.zw * .5; r = min(r, min(h.x, h.y));
  vec2 q = abs(p - b.xy - h) - h + r;
  return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r;
}
float field(vec2 p) {
  float a = box(p, boxes[0], radii[0]), b = box(p, boxes[1], radii[1]);
  if (min(boxes[1].z, boxes[1].w) < 1.) return a;
  // The voice runs along the outline.
  b += voice * (1.9 * sin(p.x * .045 - time * 6.) + 1.3 * sin(p.x * .083 + p.y * .05 + time * 4.3));
  float k = 20., h = max(k - abs(a - b), 0.) / k;
  return min(a, b) - h * h * k * .25;
}
vec3 look(vec2 p, float lod) { return textureLod(behind, clamp(p / size, .002, .998), lod).bgr; }
vec3 blurred(vec2 p, float lod) {
  float r = exp2(lod) * 1.3; vec3 sum = look(p, lod) * 2.;
  for (int i = 0; i < 8; i++) { float a = float(i) * .7854 + .39; sum += look(p + vec2(cos(a), sin(a)) * r, lod); }
  return mix(INK * 1.6, sum / 10., ready);
}
float luma(vec3 c) { return dot(c, vec3(.2126, .7152, .0722)); }
// Text must stay readable on anything: the brighter the background, the darker the material.
vec3 quiet(vec3 c, float low, float high) { return mix(c, INK, mix(low, high, smoothstep(.1, .75, luma(c)))); }
// Whatever the reflections add, the middle stays readable.
vec3 capped(vec3 c, float depth) { return c * mix(1., min(1., .43 / max(luma(c), .001)), smoothstep(.2, .5, depth)); }
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y);
}
float cloud(vec2 p) { float s = 0., a = .5; for (int i = 0; i < 4; i++) { s += a * noise(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p; a *= .5; } return s; }

float edge(float d, float light) {
  return smoothstep(2.1, .2, abs(-d - .9)) * (.10 + .62 * pow(max(light, 0.), 2.2) + .34 * pow(max(-light, 0.), 3.));
}
vec3 clear(vec2 p, vec2 n, float depth, float curve, float light) {
  // A rounded rim: light bends more and more towards the edge.
  float bend = (1. - sqrt(max(1. - curve * curve, 0.))) * 36., lod = mix(1.2, 3.1, smoothstep(0., .9, depth));
  vec3 c = vec3(blurred(p - n * bend * .92, lod).r, blurred(p - n * bend, lod).g, blurred(p - n * bend * 1.08, lod).b);
  c = mix(vec3(luma(c)), c, 1.5);
  float bright = max(luma(c), luma(mix(INK * 1.6, look(p, 5.), ready)));
  c = mix(c, INK, mix(.28, .72, smoothstep(.10, .80, bright)));
  return c + .085 * pow(curve, 2.5) * max(light, 0.) + .03 * (1. - smoothstep(0., .5, depth));
}
// A very thin skin, whose pale colours glide along the edge.
vec3 soap(vec2 p, vec2 n, float d, float curve, float light) {
  vec3 c; float rim = smoothstep(2.1, .2, abs(-d - .9));
  float t = time * .16 + voice * .5;
  float film = .55 * cloud(p * .007 + vec2(t, -t * .7)) + (p.x + p.y) * .0016 + curve * .34 + voice * .10 * sin(p.x * .03 - time * 5.);
  vec3 hue = vec3(.74, .72, .80) + vec3(.26, .24, .20) * cos(6.2832 * (film * vec3(1.0, 1.12, 1.28) + vec3(0., .36, .62)));
  c = quiet(blurred(p - n * curve * curve * 9., 1.9), .34, .74);
  c += (hue - .70) * .16;
  c = mix(c, hue, (pow(curve, 3.) * .60 + rim * .35));
  c += edge(d, light) * .8 + pow(max(light, 0.), 6.) * pow(curve, 2.) * .22;
  return c;
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * scale - gl_FragCoord.y) / scale;
  float d = field(p);
  float inside = clamp(.5 - d * scale, 0., 1.), line = rest * inside * .62;
  if (d > 60.) { color = vec4(0.); return; }
  float depth = clamp(-d / 20., 0., 1.), curve = 1. - depth;
  float shadow = .30 * exp(-max(field(p - vec2(0., 5.)), 0.) / 9.) * (1. - rest);
  if (inside <= 0. && shadow < .004) { color = vec4(0.); return; }
  vec2 e = vec2(.75, 0.);
  vec2 slope = vec2(field(p + e.xy) - field(p - e.xy), field(p + e.yx) - field(p - e.yx));
  vec2 n = slope / max(length(slope), .001);
  float light = dot(n, normalize(vec2(-.55, -.83)));
  vec3 c = kind == 1 ? soap(p, n, d, curve, light) : clear(p, n, depth, curve, light) + edge(d, light);
  c = capped(c, depth);
  float a = mix(1., .62, rest) * inside;
  color = vec4(clamp(mix(c, restColor, rest), 0., 1.) * a, a + shadow * (1. - inside));
}`;

const still = matchMedia('(prefers-reduced-motion: reduce)');

/** Values that chase their target like a slightly soft spring; a new target takes over in mid-course. */
class Springs {
  constructor(values) { this.now = [...values]; this.to = [...values]; this.speed = values.map(() => 0); }
  step(seconds) {
    if (still.matches) { this.now = [...this.to]; return false; }
    let moving = false;
    for (let t = seconds; t > 0; t -= 0.004) {
      const dt = Math.min(t, 0.004);
      this.now.forEach((v, i) => {
        // Colours (from the tenth value on) settle faster than shapes.
        const [pull, drag] = i < 10 ? [300, 27] : [2500, 100];
        this.speed[i] += (pull * (this.to[i] - v) - drag * this.speed[i]) * dt;
        this.now[i] = v + this.speed[i] * dt;
      });
    }
    this.now.forEach((v, i) => {
      if (Math.abs(v - this.to[i]) > 0.01 || Math.abs(this.speed[i]) > 0.05) moving = true;
      else this.now[i] = this.to[i];
    });
    return moving;
  }
}

export function createGlass(canvas, onLost) {
  const gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
  if (!gl) return null;
  canvas.addEventListener('webglcontextlost', onLost, { once: true });
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(gl.getAttribLocation(program, 'at'), 2, gl.FLOAT, false, 0, 0);
  const u = (name) => gl.getUniformLocation(program, name);
  const at = { size: u('size'), scale: u('scale'), boxes: u('boxes'), radii: u('radii'), rest: u('rest'), restColor: u('restColor'), ready: u('ready'), time: u('time'), voice: u('voice'), kind: u('kind') };
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([40, 30, 24, 255]));

  // rail x y w h radius, bubble x y w h radius, rest, picture ready
  let springs = null;
  let pictured = 0;
  let restColor = [0.8, 0.83, 0.86];
  let frame = 0;
  let last = 0;
  let clock = 0;
  let kind = 0;
  let volume = 0;
  let voice = 0;
  // Milliseconds between two images of the slow movements; 0 when nothing is on screen.
  let pace = 0;
  let timer = 0;

  function draw(time) {
    frame = 0;
    const dt = Math.min((time - last) / 1000, 0.05);
    const moving = springs.step(dt);
    if (!still.matches) { clock += dt; voice += (volume - voice) * Math.min(dt * 11, 1); }
    last = time;
    const scale = devicePixelRatio;
    const [w, h] = [Math.round(innerWidth * scale), Math.round(innerHeight * scale)];
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    gl.viewport(0, 0, w, h);
    const v = springs.now;
    gl.uniform2f(at.size, innerWidth, innerHeight);
    gl.uniform1f(at.scale, scale);
    gl.uniform4fv(at.boxes, [v[0], v[1], Math.max(v[2], 0), Math.max(v[3], 0), v[5], v[6], Math.max(v[7], 0), Math.max(v[8], 0)]);
    gl.uniform1fv(at.radii, [v[4], v[9]]);
    gl.uniform1f(at.rest, Math.min(Math.max(v[10], 0), 1));
    gl.uniform3fv(at.restColor, restColor);
    gl.uniform1f(at.ready, Math.min(Math.max(v[11], 0), 1));
    gl.uniform1f(at.time, clock);
    gl.uniform1f(at.voice, voice);
    gl.uniform1i(at.kind, kind);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (moving) request();
    else if (pace && !still.matches && (kind || voice > 0.005) && !timer) timer = setTimeout(() => { timer = 0; request(); }, pace);
  }
  function request() {
    if (!frame && springs) { if (!last || performance.now() - last > 100) last = performance.now() - 8; frame = requestAnimationFrame(draw); }
  }

  return {
    /** Shapes to move to; the first call places them at once. */
    shape(rail, bubble, rest, color) {
      const to = [...rail, ...bubble, rest ? 1 : 0, pictured];
      restColor = color;
      if (springs) springs.to = to; else springs = new Springs(to);
      request();
    },
    /** What it is made of, and how often its slow movements are drawn. */
    material(name, every) { kind = Math.max(['glass', 'soap'].indexOf(name), 0); pace = every; request(); },
    /** How loud the user speaks, from 0 to 1. */
    voice(level) { volume = level; if (level > 0.005 && !timer) request(); },
    /** Picture of what is behind: width, height, then BGRA rows from the top. */
    picture(buffer) {
      const [w, h] = new Uint32Array(buffer, 0, 2);
      if (!w || !h) return;
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(buffer, 8, w * h * 4));
      gl.generateMipmap(gl.TEXTURE_2D);
      pictured = 1;
      if (!springs) return;
      springs.to[11] = springs.now[11] = 1;
      request();
    },
  };
}
