import { still } from './surface.js';

const ABSENT = -1e3;

/** Follows the views as they come and tells, at any time, for how long each part has been there or gone. A new view in
 *  the middle of an opening changes where things go, not the opening. */
export function createScenes({ closes, moves }, paint) {
  let now = null;
  let gone = null;
  let from = null;
  let clock = 0;
  let last = 0;
  let frame = 0;
  let timer = 0;
  let volume = 0;
  let voice = 0;
  let every = 16;
  const since = { rail: ABSENT, bubble: ABSENT, bubbleGone: ABSENT, moved: ABSENT };

  function draw(time) {
    frame = 0;
    const dt = Math.min((time - last) / 1000, 0.05);
    last = time;
    clock += dt;
    voice += (volume - voice) * Math.min(dt * 12, 1);
    if (volume === 0 && voice < 0.005) voice = 0;
    const ago = (name) => (still.matches ? 1e3 : clock - since[name]);
    const moving = paint({ now, gone, from, dt: still.matches ? 0 : dt, clock, voice: still.matches ? 0 : voice, ago });
    if (moving || ago('rail') < closes || ago('bubble') < closes || ago('bubbleGone') < closes || ago('moved') < moves) request();
    else if (voice > 0 && !still.matches && !timer) timer = setTimeout(() => { timer = 0; request(); }, every);
  }
  function request() {
    if (frame || !now) return;
    if (!last || performance.now() - last > 100) last = performance.now() - 8;
    frame = requestAnimationFrame(draw);
  }
  return {
    /** Where things are now. What has left is remembered, to leave in its own way. */
    shape(next) {
      const before = now ?? next;
      if (!now) { since.rail = since.bubble = since.bubbleGone = -1e2; }
      if (before.resting !== next.resting) {
        if (next.resting) gone = before; else clock = 0;
        since.rail = clock;
        if (!next.resting) { since.bubble = clock; since.bubbleGone = since.moved = ABSENT; }
      } else if (!before.bubble !== !next.bubble) {
        if (!next.bubble) gone = before;
        since[next.bubble ? 'bubble' : 'bubbleGone'] = clock;
      } else if (before.tip !== next.tip && !next.resting) {
        from = before;
        since.moved = clock;
      }
      now = next;
      request();
    },
    /** Milliseconds between two images while only the voice moves. */
    material(_, pace) { every = pace || 16; request(); },
    /** How loud the user speaks, from 0 to 1. */
    voice(level) { volume = level; if (level > 0.005 && !timer) request(); },
  };
}
