<script setup>
import { invoke } from '@tauri-apps/api/core';
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { createGlass } from './glass.js';
import { t } from './lang.js';

const props = defineProps({ view: { type: Object, required: true } });

// Rail sizes must match rail_size() in main.rs.
const MARGIN = 12;
const ROW = 54;
const RAIL = 290;
const BUBBLE = 380;
const LABEL = { idle: 'free', busy: 'working', waiting: 'waiting for your answer', app: 'new conversation' };
const label = (state) => t(LABEL[state]);

const canvas = ref(null);
const words = ref(null);
const texts = ref(null);
const bubbleHeight = ref(0);
let glass = null;
// Without the glass (no WebGL, or the graphics driver restarted), a plain dark background keeps the text readable.
const plain = ref(true);
const attempt = ref(0);
let wasResting = true;

function startGlass() {
  const canvasNow = canvas.value;
  try {
    glass = createGlass(canvasNow, () => { glass = null; plain.value = true; attempt.value++; });
  } catch (e) {
    console.warn('glass', e);
    glass = null;
  }
  plain.value = !glass;
}

const resting = computed(() => props.view.phase === 'rest' && !props.view.open);
const talking = computed(() => props.view.phase !== 'rest');
const rows = computed(() => props.view.rows);
// The last dictated texts, next to the list opened by the mouse.
const recalls = computed(() => props.view.peek && props.view.recent.length > 0);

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

const railBox = computed(() => {
  const [w, h, m, r] = resting.value ? [4, 96, 0, 2]
    : props.view.open ? [RAIL, 12 + Math.max(1, rows.value.length) * ROW, MARGIN, 24]
      : [40, 12 + rows.value.length * 30, MARGIN, 20];
  return { x: props.view.side === 'left' ? m : innerWidth - m - w, y: (innerHeight - h) / 2, w, h, r };
});
const bubbleBox = computed(() => {
  const rail = railBox.value;
  const left = props.view.side === 'left';
  const h = bubbleHeight.value;
  if (!(talking.value || recalls.value) || !h) {
    // Folded into the rail, where it comes out from.
    return { x: left ? rail.x + rail.w - 24 : rail.x + 24, y: rail.y + Math.min(rail.h / 2, 33), w: 0, h: 0, r: 24 };
  }
  return { x: left ? rail.x + rail.w + MARGIN : rail.x - MARGIN - BUBBLE, y: Math.min(rail.y, innerHeight - h - 24), w: BUBBLE, h, r: 24 };
});
const place = (b) => ({ left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });
const wordsPlace = computed(() => ({ left: `${bubbleBox.value.x}px`, top: `${bubbleBox.value.y}px` }));
const list = (b) => [b.x, b.y, b.w, b.h, b.r];

const show = (sid) => invoke('show_session', { sid });
const copy = (index) => invoke('copy_text', { index });

async function takePicture() {
  try { glass?.picture(await invoke('behind')); return true; } catch { return false; }
}

// A picture at a time, so a slow PC simply gets fewer of them. In a game, the one taken before opening is enough.
let following = false;
async function follow() {
  if (following) return;
  following = true;
  while (!resting.value && !props.view.playing && glass) {
    const started = performance.now();
    if (!await takePicture()) break;
    await new Promise((done) => { setTimeout(done, Math.max(4, 33 - (performance.now() - started))); });
  }
  following = false;
}

// The outline follows the voice, as a sign that the app hears it.
let hearing = false;
async function hear() {
  if (hearing) return;
  hearing = true;
  while (glass && (props.view.phase === 'listening' || (props.view.phase === 'proposal' && props.view.voice))) {
    try { glass.voice(await invoke('voice')); } catch { break; }
    await new Promise((done) => { setTimeout(done, 33); });
  }
  glass?.voice(0);
  hearing = false;
}

let told = 0;
function tellHeight(height) {
  if (height !== told) invoke('texts_height', { height: told = height });
}

async function update() {
  await nextTick();
  const bubble = talking.value ? words.value : recalls.value && texts.value;
  bubbleHeight.value = bubble ? Math.ceil(bubble.getBoundingClientRect().height) : 0;
  tellHeight(recalls.value ? bubbleHeight.value : 0);
  const opens = wasResting && !resting.value;
  wasResting = resting.value;
  if (opens && !glass) startGlass();
  if (opens && props.view.playing) await takePicture();
  const waiting = rows.value.some((s) => s.state === 'waiting');
  glass?.shape(list(railBox.value), list(bubbleBox.value), resting.value, waiting ? [1, 0.78, 0.44] : [0.8, 0.83, 0.86]);
  glass?.material(props.view.material, resting.value ? 0 : props.view.playing ? 33 : 16);
  if (!resting.value) { follow(); hear(); }
}
onMounted(() => { startGlass(); update(); });
watch(() => props.view, update);
</script>

<template>
  <canvas ref="canvas" :key="attempt" aria-hidden="true"></canvas>
  <div v-if="plain && resting" class="line-at-rest" :style="place(railBox)"></div>
  <Transition name="fade">
    <ul v-if="!resting" :key="view.open" class="rail" :class="[view.side, { open: view.open, plain }]" :style="place(railBox)" :aria-label="t('Claude sessions')">
      <li v-for="s in rows" :key="s.sid" :class="{ on: s.selected, hint: s.hint }">
        <component :is="view.peek ? 'button' : 'div'" class="line" :type="view.peek ? 'button' : null" @click="view.peek && show(s.sid)">
          <span class="mark" :class="s.state" role="img" :aria-label="label(s.state)"></span>
          <span v-if="view.open" class="text">
            <span class="name">{{ s.name }}</span>
            <span class="sub">{{ s.hint ? t('maybe this one') : label(s.state) }}{{ s.host && ` · ${s.host}` }}</span>
          </span>
        </component>
      </li>
      <li v-if="view.open && !rows.length"><div class="line"><span class="text sub">{{ t('No Claude session is open') }}</span></div></li>
    </ul>
  </Transition>
  <Transition name="fade">
    <section v-if="talking" ref="words" class="bubble" :class="{ plain, trouble: view.phase === 'message' && view.trouble }" :style="wordsPlace" aria-live="polite">
      <p class="main" :class="{ live: view.phase === 'listening' && view.ready }">{{ main }}</p>
      <p v-if="help" class="sub">{{ help }}</p>
    </section>
    <section v-else-if="recalls" ref="texts" class="bubble recent" :class="{ plain }" :style="wordsPlace">
      <p class="sub" aria-live="polite">{{ view.copied === null ? t('Your last texts: click to copy') : t('Copied: paste it where you want') }}</p>
      <button v-for="(text, i) in view.recent" :key="i" type="button" :class="{ copied: view.copied === i }" @click="copy(i)"><span>{{ text }}</span></button>
    </section>
  </Transition>
</template>
