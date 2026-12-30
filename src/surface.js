// What the themes share: a WebGL canvas the size of the window, and the user's wish for less movement.

const VERTEX = `#version 300 es
in vec2 at; void main(){ gl_Position = vec4(at, 0., 1.); }`;

export const still = matchMedia('(prefers-reduced-motion: reduce)');

/** Four values of a box; a spring may overshoot below zero, a size may not. */
export const box4 = (v, from = 0) => [v[from], v[from + 1], Math.max(v[from + 2], 0), Math.max(v[from + 3], 0)];

/** Compiles the shader and finds its uniforms; null without WebGL. */
export function openSurface(canvas, fragment, uniforms, onLost) {
  const gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
  if (!gl) return null;
  canvas.addEventListener('webglcontextlost', onLost, { once: true });
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, fragment]]) {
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
  const at = Object.fromEntries(uniforms.map((name) => [name, gl.getUniformLocation(program, name)]));
  return {
    gl,
    at,
    /** Before each image: the window may have moved to a screen with another scale. */
    fit() {
      const scale = devicePixelRatio;
      const [w, h] = [Math.round(innerWidth * scale), Math.round(innerHeight * scale)];
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      gl.viewport(0, 0, w, h);
      gl.uniform2f(at.size, innerWidth, innerHeight);
      gl.uniform1f(at.scale, scale);
    },
  };
}
