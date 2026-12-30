<script setup>
import { invoke } from '@tauri-apps/api/core';
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { createGlass } from './glass.js';
import { t } from './lang.js';
import { createPixel } from './pixel.js';
import { still } from './surface.js';
import { createWave } from './wave.js';

// `ask` is the app; the preview of the settings answers in its place.
const props = defineProps({ view: { type: Object, required: true }, ask: { type: Function, default: invoke } });

// Sizes must match rail_size() and spacing() in main.rs; multiples of 6, the pixels of the pixel theme.
const ROW = 54;
const RAIL = 282;
const BUBBLE = 384;
// How each theme is drawn, the room it takes above the rows, and the gap between the list and the text.
const GLASS = { create: createGlass, pad: 6, gap: 12, sees: true };
const THEMES = { wave: { create: createWave, pad: 8, gap: 8, cursor: true }, pixel: { create: createPixel, pad: 12, gap: 30, cursor: true }, soap: GLASS, glass: GLASS };
// The panels run past the edge of the screen, so that nothing shows between them.
const BEYOND = 30;
const LABEL = { idle: 'free', busy: 'working', waiting: 'waiting for your answer', app: 'new conversation' };
const label = (state) => t(LABEL[state]);

const canvas = ref(null);
const words = ref(null);
const bars = ref(null);
const theme = computed(() => THEMES[props.view.material] ?? THEMES.wave);
const texts = ref(null);
const bubbleHeight = ref(0);
let glass = null;
// Without its drawing (no WebGL, or the graphics driver restarted), a plain background keeps the text readable.
const plain = ref(true);
const attempt = ref(0);
let wasResting = true;

// The text moves with the bubble drawn under it.
function carry(offset) {
  if (words.value) words.value.style.translate = offset && `0 ${offset}px`;
}

function startGlass() {
  try {
    glass = theme.value.create(canvas.value, () => { glass = null; plain.value = true; attempt.value++; carry(0); }, carry);
  } catch (e) {
    console.warn('theme', e);
    glass = null;
  }
  plain.value = !glass;
}

const resting = computed(() => props.view.phase === 'rest' && !props.view.open);
const talking = computed(() => props.view.phase !== 'rest');
const rows = computed(() => props.view.rows);
// The last dictated texts, next to the list opened by the mouse.
const recalls = computed(() => props.view.peek && props.view.recent.length > 0);

// The voice opens the cursor; otherwise it blinks at the end of the text, until the text has left.
const hearing = computed(() => props.view.phase === 'listening' && props.view.ready);
const blinks = computed(() => ['listening', 'thinking', 'proposal'].includes(props.view.phase));

const main = computed(() => ({
  listening: props.view.ready ? t('Listening…') : t('Opening the microphone…'),
  thinking: t('Transcribing…'),
  proposal: props.view.text,
  sending: props.view.text || t('Writing…'),
  message: props.view.text || props.view.message,
}[props.view.phase] ?? ''));
const help = computed(() => {
  if (props.view.phase === 'listening') {
    if (!props.view.ready) return t('Wait a moment before speaking');
    return (props.view.hold ? t('Release to finish') : t('Press again to finish')) + (props.view.can_cancel ? ` · ${t('Esc cancels')}` : '');
  }
  if (props.view.phase === 'sending') return props.view.text && t('Sending…');
  if (props.view.phase === 'message') return props.view.text && props.view.message;
  if (props.view.phase !== 'proposal') return '';
  if (props.view.unheard) return props.view.unheard;
  if (props.view.game) return t('Say “{0}”, “{1}” or “{2}”', props.view.send_word, props.view.next_word, props.view.cancel_word);
  return props.view.voice ? t('Enter or “{0}” · ↑ ↓ changes · Esc cancels', props.view.send_word) : t('Enter sends · ↑ ↓ changes · Esc cancels');
});

// The pixel theme only knows its own grid.
const snap = (v) => (props.view.material === 'pixel' ? Math.floor(v / 6) * 6 : v);
// The list stays open while the words are being found: it would fold for a tenth of a second.
let wasOpen = false;
const open = computed(() => props.view.open || (props.view.phase === 'thinking' && wasOpen));
const railBox = computed(() => {
  const { pad } = theme.value;
  const n = rows.value.length;
  const [w, h] = resting.value || (!open.value && !n) ? [4, 96] : open.value ? [RAIL, 2 * pad + Math.max(1, n) * ROW] : [42, 2 * pad + n * 30];
  return { x: props.view.side === 'left' ? 0 : innerWidth - w, y: snap((innerHeight - h) / 2), w, h };
});
const bubbleBox = computed(() => {
  const rail = railBox.value;
  const { gap } = theme.value;
  const h = bubbleHeight.value;
  if (!(talking.value || recalls.value) || !h) return null;
  // A bubble with a point goes down with the chosen row; the last texts, which have none, stay where main.rs expects them.
  const at = theme.value.cursor && talking.value && open.value ? Math.max(rows.value.findIndex((s) => s.selected), 0) : 0;
  return { x: props.view.side === 'left' ? rail.w + gap : rail.x - gap - BUBBLE, y: snap(Math.min(rail.y + at * ROW, innerHeight - h - 24)), w: BUBBLE, h };
});
const place = (b) => ({ left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });
const wordsPlace = computed(() => (bubbleBox.value ? { left: `${bubbleBox.value.x}px`, top: `${bubbleBox.value.y}px` } : { left: `${railBox.value.x - BUBBLE}px`, top: `${railBox.value.y}px` }));

/** What the theme draws, as if the edge were always on the right. */
function scene() {
  const left = props.view.side === 'left';
  const mirrored = theme.value.sees ? false : left;
  const box = ({ x, y, w, h }, beyond = 0) => (mirrored ? [innerWidth - x - w, y, w + beyond, h] : [left ? x - beyond : x, y, w + beyond, h]);
  const rail = railBox.value;
  const at = open.value ? rows.value.findIndex((s) => s.selected) : -1;
  const row = { x: rail.x, y: rail.y + theme.value.pad + at * ROW, w: rail.w, h: ROW };
  if (props.view.material === 'pixel') { row.w -= 12; if (!left) row.x += 12; }
  const middle = rail.y + (at < 0 ? Math.min(rail.h / 2, 33) : theme.value.pad + (at + 0.5) * ROW);
  const [edge] = box({ x: left ? 0 : innerWidth, y: 0, w: 0, h: 0 });
  return {
    left,
    resting: resting.value,
    waiting: rows.value.some((s) => s.state === 'waiting'),
    edge: edge - 4,
    rail: box(rail, BEYOND),
    bubble: bubbleBox.value && box(bubbleBox.value),
    chosen: at < 0 ? null : box(row, BEYOND),
    tip: at < 0 || !bubbleBox.value ? 0 : middle,
    // Where the bubble comes out from, and the chosen row when there is none.
    folded: box({ x: left ? rail.x + Math.max(rail.w - 24, 0) : rail.x + 24, y: middle - 12, w: 0, h: 24 }),
    nowhere: [edge, middle, 0, 0],
  };
}

const show = (sid) => props.ask('show_session', { sid });
const copy = (index) => props.ask('copy_text', { index });

async function takePicture() {
  try { glass?.picture(await props.ask('behind')); return true; } catch { return false; }
}

// A picture at a time, so a slow PC simply gets fewer of them. In a game, the one taken before opening is enough.
let following = false;
async function follow() {
  if (following) return;
  following = true;
  while (!resting.value && !props.view.playing && glass && theme.value.sees) {
    const started = performance.now();
    if (!await takePicture()) break;
    await new Promise((done) => { setTimeout(done, Math.max(4, 33 - (performance.now() - started))); });
  }
  following = false;
}

// Five bars open out of the cursor; the middle one stays a cursor, even in a silence.
const REACH = [0.5, 0.8, 1, 0.8, 0.5];
let heard = [0, 0, 0];
function moveBars(level) {
  heard = [still.matches ? 0.6 : level, ...heard.slice(0, 2)];
  [...(bars.value?.children ?? [])].forEach((bar, i) => {
    const near = heard[Math.abs(i - 2)];
    bar.style.setProperty('--tall', (i === 2 ? 0.9 + near * 0.45 : 0.25 + near * REACH[i]).toFixed(2));
    bar.style.setProperty('--blocks', i === 2 ? 4 + Math.round(near * 2) : 1 + Math.round(near * REACH[i] * 4));
  });
}

// The outline follows the voice, as a sign that the app hears it.
let polling = false;
async function hear() {
  if (polling) return;
  polling = true;
  while (props.view.phase === 'listening' || (props.view.phase === 'proposal' && props.view.voice)) {
    try { const level = await props.ask('voice'); glass?.voice(level); moveBars(level); } catch { break; }
    await new Promise((done) => { setTimeout(done, props.view.material === 'pixel' ? 83 : 33); });
  }
  glass?.voice(0);
  polling = false;
}

let drawn = null;
let told = 0;
function tellHeight(height) {
  if (height !== told) props.ask('texts_height', { height: told = height });
}

async function update() {
  await nextTick();
  const bubble = talking.value ? words.value : recalls.value && texts.value;
  bubbleHeight.value = bubble ? -snap(-Math.ceil(bubble.getBoundingClientRect().height)) : 0;
  tellHeight(recalls.value ? bubbleHeight.value : 0);
  const opens = wasResting && !resting.value;
  wasResting = resting.value;
  wasOpen = open.value;
  if (opens && !glass) startGlass();
  if (opens && props.view.playing && theme.value.sees) await takePicture();
  const now = scene();
  // The colour of the line at rest, for the themes that see through.
  now.color = now.waiting ? [1, 0.78, 0.44] : [0.8, 0.83, 0.86];
  // Until the next drawing, the text stays where its bubble still is.
  if (glass && drawn?.bubble && now.bubble && drawn.bubble[1] !== now.bubble[1]) carry(drawn.bubble[1] - now.bubble[1]);
  drawn = now;
  glass?.shape(now);
  glass?.material(props.view.material, resting.value ? 0 : props.view.playing || props.view.material === 'pixel' ? 33 : 16);
  if (!resting.value) { follow(); hear(); }
}
// Another theme is another drawing, on a new canvas.
watch(() => theme.value.create, async () => {
  glass = null;
  attempt.value++;
  await nextTick();
  startGlass();
  update();
});
watch(() => props.view.material, (name) => { document.documentElement.dataset.theme = name; }, { immediate: true });
onMounted(() => { startGlass(); update(); });
watch(() => props.view, update);
</script>

<template>
  <canvas ref="canvas" :key="attempt" aria-hidden="true"></canvas>
  <div v-if="plain && resting" class="line-at-rest" :style="place(railBox)"></div>
  <Transition name="fade">
    <ul v-if="!resting" :key="open" class="rail" :class="[view.side, { open, plain }]" :style="place(railBox)" :aria-label="t('Claude sessions')">
      <li v-for="s in rows" :key="s.sid" :class="{ on: s.selected, hint: s.hint }">
        <component :is="view.peek ? 'button' : 'div'" class="line" :type="view.peek ? 'button' : null" @click="view.peek && show(s.sid)">
          <span class="mark" :class="s.state" role="img" :aria-label="label(s.state)"></span>
          <span v-if="open" class="text">
            <span class="name">{{ s.name }}</span>
            <span class="sub">{{ s.hint ? t('maybe this one') : label(s.state) }}{{ s.host && ` · ${s.host}` }}</span>
          </span>
        </component>
      </li>
      <li v-if="open && !rows.length"><div class="line"><span class="text sub">{{ t('No Claude session is open') }}</span></div></li>
    </ul>
  </Transition>
  <Transition name="fade">
    <section v-if="talking" ref="words" class="bubble" :class="{ plain, trouble: view.phase === 'message' && view.trouble }" :style="wordsPlace" aria-live="polite">
      <p class="main" :class="{ live: view.phase === 'listening' && view.ready }">
        <span v-if="theme.cursor" class="prompt" aria-hidden="true"></span>
        <span class="said" :class="{ unseen: hearing && theme.cursor }">{{ main }}<span v-if="theme.cursor && blinks" class="cursor" :class="view.phase" aria-hidden="true"></span></span>
        <span v-if="hearing && theme.cursor" ref="bars" class="bars" aria-hidden="true"><i v-for="n in 5" :key="n"></i></span>
      </p>
      <p v-if="help" class="sub">{{ help }}</p>
    </section>
    <section v-else-if="recalls" ref="texts" class="bubble recent" :class="{ plain }" :style="wordsPlace">
      <p class="sub" aria-live="polite">{{ view.copied === null ? t('Your last texts: click to copy') : t('Copied: paste it where you want') }}</p>
      <button v-for="(text, i) in view.recent" :key="i" type="button" :class="{ copied: view.copied === i }" @click="copy(i)"><span>{{ text }}</span></button>
    </section>
  </Transition>
</template>
