<script setup>
import { invoke } from '@tauri-apps/api/core';
import { h, computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { inFrench, t } from './lang.js';

const PAGES = { dictation: 'Dictation', microphone: 'Microphone', models: 'Models', claude: 'Claude', look: 'Appearance', app: 'App' };
const THEMES = [['wave', 'Chevron wave'], ['pixel', 'Pixel'], ['soap', 'Soap bubble'], ['glass', 'Glass']];
const pictures = import.meta.glob('./themes/*.webp', { eager: true, query: '?url', import: 'default' });
// The theme that plays in its card, since the last click on it.
const played = ref(null);
const plays = ref(0);
function tryTheme(material, card) {
  played.value = { material, scale: card.clientWidth / 740, seen: false };
  plays.value++;
  set({ material });
}
function playEnds(event) {
  if (event.origin === location.origin && event.data === 'demo ends') played.value = null;
}
onMounted(() => { addEventListener('message', playEnds); });
onUnmounted(() => { removeEventListener('message', playEnds); });
const o = ref(null);
const page = ref('dictation');
const step = ref(-1); // of the first start, -1 once it is over
const error = ref('');
const downloads = ref({});

const number = (n, digits = 1) => n.toLocaleString(inFrench.value ? 'fr-FR' : 'en-US', { minimumFractionDigits: digits, maximumFractionDigits: digits });
const size = (bytes) => (bytes >= 1e9 ? t('{0} GB', number(bytes / 1e9)) : t('{0} MB', Math.round(bytes / 1e6)));
const pick = (pair) => pair[inFrench.value ? 1 : 0];
const model = (id) => o.value.models.find((m) => m.id === id);

/** Asks the app for something; what goes wrong is said to the user. */
async function ask(command, args) {
  try {
    error.value = '';
    return { value: await invoke(command, args) };
  } catch (e) {
    error.value = String(e);
    return null;
  }
}
async function refresh() {
  const answer = await ask('options');
  if (!answer) return;
  inFrench.value = answer.value.french;
  document.documentElement.lang = inFrench.value ? 'fr' : 'en';
  o.value = answer.value;
}
async function set(changes) {
  await ask('set_options', { changes });
  const said = error.value;
  await refresh();
  error.value ||= said;
}
const config = computed(() => o.value.config);
const languages = computed(() => {
  const names = new Intl.DisplayNames(inFrench.value ? 'fr' : 'en', { type: 'language' });
  const codes = [...new Set(['en', 'fr', 'de', 'es', 'it', 'nl', 'pl', 'pt', config.value.language])].filter((c) => c !== 'auto');
  const name = (code) => { try { return names.of(code).replace(/^./, (c) => c.toUpperCase()); } catch { return code; } };
  return [...codes.map((c) => [c, name(c)]), ['auto', t('Found by the model')]];
});
async function setWords(name, field) {
  await set({ [name]: field.value.split(',').map((w) => w.trim()).filter(Boolean) });
  field.value = config.value[name].join(', ');
}

// ---- text
const TEXT = [
  ['spoken_punctuation', 'Spoken punctuation', 'Say “comma”, “question mark”, “new line”, “open quote”… and the mark is written.'],
  ['drop_hesitations', 'Remove hesitations', '“Um”, “uh” and small words said twice are left out.'],
  ['space_after', 'End with a space', 'So that two dictations in a row do not stick together.'],
];
const own = ref([]);
watch(() => o.value && JSON.stringify(config.value.replacements), (saved) => {
  // A line being filled in is not saved yet, and must stay.
  if (saved && saved !== JSON.stringify(complete())) own.value = JSON.parse(saved);
});
const complete = () => own.value.map((r) => ({ heard: r.heard.trim(), written: r.written.trim() })).filter((r) => r.heard && r.written);
async function addWord() {
  if (own.value.every((r) => r.heard && r.written)) own.value.push({ heard: '', written: '' });
  await nextTick();
  [...document.querySelectorAll('.own')].at(-1)?.querySelector('input').focus();
}
const saveWords = () => set({ replacements: complete() });

// ---- shortcuts
const waiting = ref('');
const KEYS = { 32: 'Space', 33: 'PageUp', 34: 'PageDown', 35: 'End', 36: 'Home', 37: 'ArrowLeft', 38: 'ArrowUp', 39: 'ArrowRight', 40: 'ArrowDown', 45: 'Insert', 46: 'Delete',
  186: 'Semicolon', 187: 'Equal', 188: 'Comma', 189: 'Minus', 190: 'Period', 191: 'Slash', 192: 'Backquote', 219: 'BracketLeft', 220: 'Backslash', 221: 'BracketRight', 222: 'Quote' };
const NAMES = { PageUp: 'Page Up', PageDown: 'Page Down', ArrowLeft: 'Left', ArrowUp: 'Up', ArrowRight: 'Right', ArrowDown: 'Down', Control: 'Ctrl', Super: 'Win' };
// Windows knows a key by what is printed on it, not by its place: `code` would be wrong on an AZERTY keyboard.
function keyName(code) {
  if (code >= 48 && code <= 57) return `Digit${code - 48}`;
  if (code >= 65 && code <= 90) return `Key${String.fromCharCode(code)}`;
  if (code >= 96 && code <= 105) return `Numpad${code - 96}`;
  if (code >= 112 && code <= 135) return `F${code - 111}`;
  return KEYS[code];
}
const pretty = (shortcut) => shortcut.split('+').map((k) => o.value.printed[k]?.toUpperCase() ?? t(NAMES[k] ?? k.replace(/^(Key|Digit)/, '').replace('Numpad', 'Num '))).join(' + ');
// The shortcut of a target or, when it has none, the one to press twice.
const Key = ({ name }) => {
  const other = name === 'claude_shortcut' ? 'field_shortcut' : 'claude_shortcut';
  if (`${config.value.doubled}_shortcut` === name) return h('span', { class: 'twice' }, t('{0}, twice', pretty(config.value[other])));
  return h('button', { type: 'button', class: ['key', { wait: waiting.value === name }], onClick: () => listenFor(name) }, waiting.value === name ? t('Press it…') : pretty(config.value[name]));
};
Key.props = ['name'];
async function listenFor(name) {
  if (waiting.value) return stopListening();
  waiting.value = name;
  await ask('pause_shortcuts', { pause: true });
}
async function stopListening() {
  if (!waiting.value) return;
  waiting.value = '';
  await ask('pause_shortcuts', { pause: false });
}
async function keydown(e) {
  if (!waiting.value) return;
  e.preventDefault();
  if (e.repeat || ['Alt', 'AltGraph', 'Control', 'Shift', 'Meta'].includes(e.key)) return;
  if (e.key === 'Escape') { stopListening(); return; }
  const key = keyName(e.keyCode);
  if (!key) { error.value = t('This key cannot be a shortcut.'); return; }
  const name = waiting.value;
  waiting.value = '';
  await set({ [name]: [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Super', key].filter(Boolean).join('+') });
  // Refused: the old ones have to come back.
  if (error.value) { const said = error.value; await ask('pause_shortcuts', { pause: false }); error.value = said; }
}

// ---- microphone
const level = ref(0);
const trying = ref(false);
const heard = ref('');
async function tryMicrophone() {
  trying.value = true;
  heard.value = t('Speak for four seconds…');
  const answer = ask('try_microphone');
  let over = false;
  answer.then(() => { over = true; });
  while (!over) {
    level.value = await invoke('voice').catch(() => 0) * 100;
    await new Promise((done) => { setTimeout(done, 50); });
  }
  const result = (await answer)?.value;
  level.value = 0;
  trying.value = false;
  if (!result) heard.value = '';
  else if (result.silent) heard.value = t('I hear nothing. Is the microphone muted?');
  else if (result.cut > 30) heard.value = t('I hear you, but this microphone cuts the sound {0} % of the time: words may be missing.', result.cut);
  else heard.value = t('I hear you well.');
}

// ---- models
const choice = (profile) => {
  const m = o.value.models.find((x) => x.path === profile.model);
  return `${m?.id ?? 'other'}:${profile.compute}`;
};
const choices = computed(() => {
  const list = [];
  for (const m of o.value.models.filter((x) => x.installed)) {
    if (o.value.computer.gpu) list.push([`${m.id}:gpu`, t('{0}, graphics card', m.name)]);
    list.push([`${m.id}:cpu`, t('{0}, processor', m.name)]);
  }
  for (const profile of [config.value.desk, config.value.game]) {
    const value = choice(profile);
    if (list.every(([v]) => v !== value)) list.push([value, model(value.split(':')[0]) ? t('{0}, not installed', model(value.split(':')[0]).name) : t('File chosen by hand')]);
  }
  return list;
});
function choose(use, value) {
  const [id, compute] = value.split(':');
  if (model(id)) set({ [use]: { model: model(id).path, compute, threads: 0 } });
}
const best = computed(() => o.value.plans[0]);
const advised = computed(() => choice(config.value.desk) === choice(best.value.desk) && choice(config.value.game) === choice(best.value.game));
const used = (m) => [config.value.desk, config.value.game].some((p) => p.model === m.path);
const time = (m) => (o.value.computer.gpu ? m.gpu ?? m.cpu : m.cpu);
const computerName = computed(() => [o.value.computer.cpu, o.value.computer.gpu?.name ?? t('no usable graphics card')]
  .map((name) => name.replace(/\((R|TM)\)|^(AMD|Intel|NVIDIA GeForce|NVIDIA)\s|\s(\d+-Core Processor|CPU @.*|with Radeon.*)$/g, '').trim()).join(' · '));

let polling = null;
async function follow() {
  if (polling) return;
  polling = setInterval(async () => {
    const before = Object.keys(downloads.value);
    downloads.value = await invoke('downloads').catch(() => ({}));
    const now = Object.values(downloads.value);
    if (before.some((id) => !downloads.value[id])) {
      await refresh();
      // The app tries the new model at once: its speed is known a few seconds later.
      setTimeout(refresh, 8000);
    }
    if (now.every((d) => d.error)) { clearInterval(polling); polling = null; }
  }, 500);
}
async function download(ids) {
  for (const id of ids) if (!model(id).installed) await ask('download', { id });
  downloads.value = await invoke('downloads').catch(() => ({}));
  follow();
}
async function stopDownload(id) {
  await ask('stop_download', { id });
  downloads.value = await invoke('downloads').catch(() => ({}));
}
async function apply(plan) {
  await set({ desk: plan.desk, game: plan.game });
  if (!error.value) await download(plan.models);
}
const removing = ref('');
async function remove(id) {
  removing.value = '';
  await ask('remove_model', { id });
  const said = error.value;
  await refresh();
  error.value ||= said;
}

// ---- computers
const hosts = ref(null);
const adding = ref(null);
async function findHosts() {
  hosts.value = (await ask('hosts'))?.value ?? hosts.value;
}
async function addHost() {
  const remote = { name: adding.value.name.trim(), target: adding.value.target.trim() };
  await set({ remotes: [...config.value.remotes, remote] });
  if (error.value) return;
  adding.value = null;
  hosts.value = [...hosts.value ?? [], { ...remote, sessions: undefined }];
  findHosts();
}
async function removeHost(name) {
  removing.value = '';
  await set({ remotes: config.value.remotes.filter((r) => r.name !== name) });
  hosts.value = hosts.value.filter((h) => h.name !== name);
}
const count = (n) => (n === undefined ? t('searching…') : n === null ? t('no answer') : n > 1 ? t('{0} sessions', n) : n ? t('1 session') : t('no session'));

// ---- updates
const update = ref({ state: 'unknown' });
const updateTitle = computed(() => ({
  available: t('Version {0} is ready to install', update.value.version),
  checking: t('Looking…'),
  downloading: t('Download: {0} %', update.value.percent),
  latest: t('You have the last version'),
}[update.value.state] ?? t('New versions')));
const readUpdate = async () => { update.value = await invoke('updates').catch(() => update.value); };
async function lookForUpdate() {
  update.value = { state: 'checking' };
  update.value = (await ask('check_updates'))?.value ?? { state: 'unknown' };
}
async function install() {
  update.value = { state: 'downloading', percent: 0 };
  const watching = setInterval(readUpdate, 400);
  // When it works, the app closes before it can answer.
  const answer = await ask('install_update');
  clearInterval(watching);
  if (answer) update.value = answer.value;
}

// ---- app
const resetting = ref(false);
async function reset() {
  resetting.value = false;
  await ask('reset_options');
  const said = error.value;
  await refresh();
  error.value ||= said;
}
async function setStartup(on) {
  await ask('set_startup', { on });
  const said = error.value;
  await refresh();
  error.value ||= said;
}
function go(id) {
  stopListening();
  page.value = id;
  heard.value = '';
  removing.value = '';
  if (id === 'claude') findHosts();
  if (id === 'app') readUpdate();
}

// ---- first start
const plan = ref('0');
const startup = ref(true);
const trial = ref('');
const field = ref(null);
const plans = computed(() => o.value.plans.map((p, i) => ({
  ...p, id: String(i), name: p.models.map((id) => model(id).name).join(' + '),
  size: size(p.models.reduce((n, id) => n + model(id).size, 0)), here: p.models.every((id) => model(id).installed),
})));
const running = computed(() => Object.entries(downloads.value));
const failed = computed(() => running.value.find(([, d]) => d.error));
const loading = computed(() => {
  const ids = plans.value[Number(plan.value)]?.models ?? [];
  const total = ids.reduce((n, id) => n + model(id).size, 0);
  const done = ids.reduce((n, id) => n + model(id).size * (model(id).installed ? 100 : downloads.value[id]?.percent ?? 0), 0);
  return Math.floor(done / total);
});
const ready = computed(() => o.value.models.some((m) => m.installed && m.path === config.value.desk.model));
async function next() {
  if (step.value === 0) {
    if (plan.value === 'later') { step.value = -1; page.value = 'models'; return; }
    await apply(o.value.plans[Number(plan.value)]);
    if (error.value) return;
  }
  if (step.value === 2) { await stopListening(); await setStartup(startup.value); }
  step.value += 1;
  heard.value = '';
  if (step.value > 3) { step.value = -1; page.value = 'dictation'; } else if (step.value === 3) { await nextTick(); field.value?.focus(); }
}

const focus = async () => {
  if (waiting.value || !o.value) return;
  await refresh();
  const wanted = await invoke('wanted_page').catch(() => null);
  if (wanted && step.value < 0) go(wanted);
};
onMounted(async () => {
  await refresh();
  if (o.value?.first) step.value = 0;
  else await focus();
  downloads.value = await invoke('downloads').catch(() => ({}));
  if (Object.keys(downloads.value).length) follow();
  addEventListener('keydown', keydown);
  addEventListener('focus', focus);
  addEventListener('blur', stopListening);
});
onUnmounted(() => clearInterval(polling));
</script>

<template>
  <main v-if="o && step >= 0" class="step">
    <template v-if="step === 0">
      <h1>{{ t('A model that suits your PC') }}</h1>
      <p class="lead">{{ t('{0}. The model is downloaded once, then everything works offline.', computerName) }}</p>
      <div class="choice" role="radiogroup" :aria-label="t('Model')">
        <button v-for="(p, i) in plans" :key="p.id" type="button" role="radio" :aria-checked="plan === p.id" @click="plan = p.id">
          <b>{{ p.name }}</b><span class="size">{{ p.here ? t('installed') : p.size }}</span><p>{{ i ? '' : t('Recommended.') + ' ' }}{{ p.why }}</p>
        </button>
        <button type="button" role="radio" :aria-checked="plan === 'later'" @click="plan = 'later'"><b>{{ t('Let me choose') }}</b><span class="size"></span><p>{{ t('Opens the whole list.') }}</p></button>
      </div>
    </template>
    <template v-else-if="step === 1">
      <h1>{{ t('Does your microphone hear you?') }}</h1>
      <p class="lead">{{ t('Start the test and say something: the bar must move.') }}</p>
      <select :value="config.microphone" :aria-label="t('Microphone in use')" @change="set({ microphone: $event.target.value })">
        <option value="">{{ t('Automatic: {0}', o.automatic ?? t('no microphone')) }}</option>
        <option v-for="m in o.microphones" :key="m.id" :value="m.id">{{ m.name }}{{ m.fake ? t(' (virtual)') : '' }}</option>
      </select>
      <label class="spoken">{{ t('Spoken language') }}<select :value="config.language" @change="set({ language: $event.target.value })"><option v-for="[v, name] in languages" :key="v" :value="v">{{ name }}</option></select></label>
      <progress class="meter" max="100" :value="level" :aria-label="t('Microphone level')"></progress>
      <div><button type="button" class="btn" :disabled="trying" @click="tryMicrophone">{{ t('Test the microphone') }}</button></div>
      <p aria-live="polite">{{ heard }}</p>
    </template>
    <template v-else-if="step === 2">
      <h1>{{ t('One shortcut') }}</h1>
      <p class="lead">{{ t('Hold it while you speak. For Claude, tap it once first, then hold.') }}</p>
      <div>
        <div class="row"><div><b>{{ t('Dictate into the active field') }}</b><p>{{ t('Click the shortcut to change it.') }}</p></div><Key name="field_shortcut" /></div>
        <div class="row"><b>{{ t('Dictate to Claude') }}</b><Key name="claude_shortcut" /></div>
        <div class="row"><b>{{ t('Start with Windows') }}</b><button type="button" class="switch" role="switch" :aria-checked="startup" :aria-label="t('Start with Windows')" @click="startup = !startup"></button></div>
      </div>
    </template>
    <template v-else>
      <h1>{{ t('Try it') }}</h1>
      <p class="lead">{{ t('Hold {0} and speak: your text appears here.', pretty(config.field_shortcut)) }}</p>
      <textarea ref="field" v-model="trial" :aria-label="t('Dictated text')" :placeholder="ready ? t('Your text will appear here.') : t('The model is still being downloaded.')"></textarea>
    </template>
    <div class="foot">
      <span v-if="failed" class="warn">{{ failed[1].error }} {{ t('The download will go on from where it stopped.') }}</span>
      <span v-else-if="running.length">{{ running.some(([, d]) => d.checking) && loading > 98 ? t('Checking the model…') : t('Download: {0} %', loading) }}</span>
      <span v-else>{{ t('Step {0} of 4', step + 1) }}</span>
      <button v-if="failed" type="button" class="btn" @click="download([failed[0]])">{{ t('Try again') }}</button>
      <button v-if="step" type="button" class="btn quiet" @click="step -= 1">{{ t('Back') }}</button>
      <button type="button" class="btn main" @click="next">{{ step === 3 ? t('Finish') : step === 0 && plan !== 'later' && !plans[Number(plan)].here ? t('Download') : t('Continue') }}</button>
    </div>
  </main>

  <div v-else-if="o" class="options">
    <nav aria-label="Options">
      <button v-for="(name, id) in PAGES" :key="id" type="button" :aria-current="page === id ? 'page' : null" @click="go(id)">{{ t(name) }}</button>
      <small>{{ t('Your voice stays on this PC.') }}</small>
    </nav>
    <main :key="page" class="pane">
      <h1>{{ t(PAGES[page]) }}</h1>

      <template v-if="page === 'dictation'">
        <p class="lead">{{ t('The shortcuts work everywhere, even over a full-screen app.') }}</p>
        <section class="group"><h2>{{ t('Shortcuts') }}</h2>
          <div class="row"><div><b>{{ t('One shortcut or two') }}</b><p>{{ config.doubled === 'no' ? t('Each has its own.') : config.press === 'hold' ? t('To double it, tap once, then press again and hold while you speak.') : t('To double it, press twice quickly.') }}</p></div>
            <select :value="config.doubled" :aria-label="t('One shortcut or two')" @change="set({ doubled: $event.target.value })"><option v-for="[v, name] in [['no', 'Two shortcuts'], ['claude', 'One, doubled for Claude'], ['field', 'One, doubled for the active field']]" :key="v" :value="v">{{ t(name) }}</option></select></div>
          <div class="row"><div><b>{{ t('Dictate to Claude') }}</b><p>{{ t('The text goes to the chosen session, once you agree.') }}</p></div>
            <Key name="claude_shortcut" /></div>
          <div class="row"><div><b>{{ t('Dictate into the active field') }}</b><p>{{ t('The text is typed where the cursor is.') }}</p></div>
            <Key name="field_shortcut" /></div>
          <div class="row"><div><b>{{ t('How to dictate') }}</b><p>{{ config.press === 'hold' ? t('You hold the key while you speak.') : t('One press to start, one press to finish.') }}</p></div>
            <div class="seg" role="group" :aria-label="t('How to dictate')"><button v-for="[v, name] in [['hold', 'Hold'], ['toggle', 'Press']]" :key="v" type="button" :aria-pressed="config.press === v" @click="set({ press: v })">{{ t(name) }}</button></div></div>
        </section>
        <section class="group"><h2>{{ t('Your text') }}</h2>
          <div v-for="[id, name, about] in TEXT" :key="id" class="row"><div><b>{{ t(name) }}</b><p>{{ t(about) }}</p></div>
            <button type="button" class="switch" role="switch" :aria-checked="config[id]" :aria-label="t(name)" @click="set({ [id]: !config[id] })"></button></div>
          <div class="row"><div><b>{{ t('Your own words') }}</b><p>{{ t('For a name the model gets wrong, or a long text behind a short word.') }}</p></div>
            <button type="button" class="btn" @click="addWord">{{ t('Add a word') }}</button></div>
          <div v-for="(r, i) in own" :key="i" class="own">
            <input v-model="r.heard" :aria-label="t('When you say')" :placeholder="t('When you say')" maxlength="60" autocomplete="off" @change="saveWords">
            <input v-model="r.written" :aria-label="t('Write')" :placeholder="t('Write')" maxlength="500" autocomplete="off" @change="saveWords">
            <button type="button" class="btn quiet" :aria-label="t('Remove {0}', r.heard)" @click="own.splice(i, 1); saveWords()">{{ t('Remove') }}</button></div>
        </section>
        <section class="group"><h2>{{ t('Languages') }}</h2>
          <div class="row"><div><b>{{ t('Spoken language') }}</b><p>{{ t('Some models make fewer mistakes when they know it beforehand.') }}</p></div>
            <select :value="config.language" :aria-label="t('Spoken language')" @change="set({ language: $event.target.value })"><option v-for="[v, name] in languages" :key="v" :value="v">{{ name }}</option></select></div>
          <div class="row"><div><b>{{ t('Language of the app') }}</b></div>
            <div class="seg" role="group" :aria-label="t('Language of the app')"><button v-for="[v, name] in [['auto', t('Like Windows')], ['en', 'English'], ['fr', 'Français']]" :key="v" type="button" :aria-pressed="config.interface === v" @click="set({ interface: v })">{{ name }}</button></div></div>
        </section>
        <section class="group"><h2>{{ t('Sending by voice') }}</h2>
          <div class="row"><div><b>{{ t('Confirm by voice') }}</b><p>{{ config.voice_commands ? t('These words, and “{0}” for the next session, are only listened to while your message for Claude is on screen.', o.speaks_french ? 'l’autre' : 'next') : t('Enter is the only way to send. For a message dictated over a full-screen app, you will have to leave that app.') }}</p></div>
            <button type="button" class="switch" role="switch" :aria-checked="config.voice_commands" :aria-label="t('Confirm by voice')" @click="set({ voice_commands: !config.voice_commands })"></button></div>
          <div v-if="config.voice_commands" class="row"><div><b>{{ t('Words that send') }}</b><p>{{ t('Say one alone, after your dictation. Separate them with commas.') }}</p></div>
            <input :value="config.send_words.join(', ')" :aria-label="t('Words that send')" maxlength="200" autocomplete="off" @change="setWords('send_words', $event.target)"></div>
          <div v-if="config.voice_commands" class="row"><div><b>{{ t('Words that cancel') }}</b><p>{{ t('To forget the message on screen.') }}</p></div>
            <input :value="config.cancel_words.join(', ')" :aria-label="t('Words that cancel')" maxlength="200" autocomplete="off" @change="setWords('cancel_words', $event.target)"></div>
        </section>
      </template>

      <template v-else-if="page === 'microphone'">
        <p class="lead">{{ t('Nothing is recorded on the disk. Between two dictations, the sound is thrown away as it comes in.') }}</p>
        <section class="group"><h2>{{ t('Source') }}</h2>
          <div class="row"><div><b>{{ t('Microphone in use') }}</b><p>{{ t('Automatic picks a real microphone and avoids the virtual ones, which may cut words.') }}</p></div>
            <select :value="config.microphone" :aria-label="t('Microphone in use')" @change="heard = ''; set({ microphone: $event.target.value })">
              <option value="">{{ t('Automatic: {0}', o.automatic ?? t('no microphone')) }}</option>
              <option v-for="m in o.microphones" :key="m.id" :value="m.id">{{ m.name }}{{ m.fake ? t(' (virtual)') : '' }}</option>
              <option v-if="config.microphone && !o.microphones.some((m) => m.id === config.microphone)" :value="config.microphone">{{ t('Unplugged, automatic for now') }}</option>
            </select></div>
          <div class="row"><div><b>{{ t('Between two dictations') }}</b><p>{{ { always: t('No waiting. Windows shows its microphone icon all the time.'), minute: t('Stays open for a minute. After a break, a wireless headset takes half a second to wake up.'), no: t('Each dictation waits for the microphone to wake up.') }[config.keep_microphone] }}</p></div>
            <div class="seg" role="group" :aria-label="t('Between two dictations')"><button v-for="[v, name] in [['always', 'Open'], ['minute', '1 minute'], ['no', 'Closed']]" :key="v" type="button" :aria-pressed="config.keep_microphone === v" @click="set({ keep_microphone: v })">{{ t(name) }}</button></div></div>
        </section>
        <section class="group"><h2>{{ t('Sound of this PC') }}</h2>
          <div class="row"><div><b>{{ t('While you speak') }}</b><p>{{ { same: t('It stays as it is.'), lower: t('It gets quieter, and comes back when you are done.'), mute: t('It goes silent, and comes back when you are done.') }[config.sound] }}</p></div>
            <div class="seg" role="group" :aria-label="t('While you speak')"><button v-for="[v, name] in [['same', 'Unchanged'], ['lower', 'Lowered'], ['mute', 'Muted']]" :key="v" type="button" :aria-pressed="config.sound === v" @click="set({ sound: v })">{{ t(name) }}</button></div></div>
        </section>
        <section class="group"><h2>{{ t('Test') }}</h2>
          <div class="row"><div><b>{{ t('Level of your voice') }}</b><p aria-live="polite">{{ heard || t('Checks that the microphone hears you and does not cut the sound.') }}</p></div>
            <button type="button" class="btn" :disabled="trying" @click="tryMicrophone">{{ t('Test the microphone') }}</button></div>
          <progress class="meter" max="100" :value="level" :aria-label="t('Microphone level')"></progress>
        </section>
      </template>

      <template v-else-if="page === 'models'">
        <div class="pc"><div><b>{{ computerName }}</b><p>{{ best.why }}</p></div>
          <button type="button" class="btn" :disabled="advised && best.models.every((id) => model(id).installed)" @click="apply(best)">{{ advised ? t('Advice followed') : t('Follow this advice') }}</button></div>
        <section class="group"><h2>{{ t('Models in use') }}</h2>
          <div v-for="[use, title] in [['desk', t('Most of the time')], ['game', t('When an app is in full screen')]]" :key="use" class="row">
            <div><b>{{ title }}</b><p v-if="use === 'game' && o.computer.gpu">{{ config.game.compute === 'gpu' ? t('The graphics card will be shared with this app.') : t('The graphics card is left to this app.') }}</p></div>
            <select :value="choice(config[use])" :aria-label="title" @change="choose(use, $event.target.value)"><option v-for="[v, name] in choices" :key="v" :value="v">{{ name }}</option></select>
          </div>
        </section>
        <section class="group"><h2>{{ t('Available') }}</h2>
          <div v-for="m in o.models" :key="m.id" class="model">
            <div><b>{{ m.name }}</b><p>{{ pick(m.about) }} {{ pick(m.languages) }}, {{ size(m.size) }}. {{ m.licence }}.</p><p v-if="downloads[m.id]?.error" class="warn">{{ downloads[m.id].error }}</p></div>
            <div class="num">{{ number(m.errors[o.speaks_french ? 1 : 0]) }}<small>{{ t('errors / 100 words') }}</small></div>
            <div class="num">{{ time(m) == null ? t('not measured') : `${number(time(m) / 1000, 2)} s` }}<small>{{ time(m) == null ? (m.installed ? t('at first use') : t('once installed')) : t('for 3 s of speech') }}</small></div>
            <div class="act">
              <template v-if="downloads[m.id] && !downloads[m.id].error">
                <span class="size">{{ downloads[m.id].checking ? t('Checking') : `${downloads[m.id].percent} %` }}</span>
                <button type="button" class="btn quiet" :aria-label="t('Stop the download of {0}', m.name)" @click="stopDownload(m.id)">{{ t('Stop') }}</button>
              </template>
              <template v-else-if="m.installed">
                <template v-if="removing === m.id"><button type="button" class="btn" @click="remove(m.id)">{{ t('Remove') }}</button><button type="button" class="btn quiet" @click="removing = ''">{{ t('Keep') }}</button></template>
                <template v-else><span class="tag">{{ used(m) ? t('In use') : t('Installed') }}</span><button v-if="!used(m)" type="button" class="btn quiet" :aria-label="t('Remove {0}', m.name)" @click="removing = m.id">{{ t('Remove') }}</button></template>
              </template>
              <button v-else type="button" class="btn" :aria-label="t('Install {0}', m.name)" @click="download([m.id])">{{ downloads[m.id]?.error ? t('Try again') : t('Install') }}</button>
            </div>
          </div>
        </section>
      </template>

      <template v-else-if="page === 'claude'">
        <p class="lead">{{ t('stdvox finds the open sessions by itself. Nothing leaves without your say-so.') }}</p>
        <section class="group"><h2>{{ t('Session offered first') }}</h2>
          <div class="row"><div><b>{{ t('The one of the terminal you are in, or else the last active one') }}</b><p>{{ t('If your message starts with the name of a session, that one is chosen.') }}</p></div></div>
        </section>
        <section class="group"><h2>{{ t('Computers') }}</h2>
          <div v-for="h in hosts ?? [{ name: '', sessions: undefined }]" :key="h.name" class="row">
            <div><b>{{ h.name || t('This PC') }}</b><p>{{ h.name ? t('Sessions in tmux, over SSH: {0}', h.target) : t('Sessions in Windows Terminal.') }}</p></div>
            <div class="confirm">
              <template v-if="h.name && removing === h.name"><button type="button" class="btn" @click="removeHost(h.name)">{{ t('Remove') }}</button><button type="button" class="btn quiet" @click="removing = ''">{{ t('Keep') }}</button></template>
              <template v-else><button v-if="h.name" type="button" class="btn quiet" :aria-label="t('Remove {0}', h.name)" @click="removing = h.name">{{ t('Remove') }}</button><span class="tag" :class="{ warn: h.sessions === null }">{{ count(h.sessions) }}</span></template>
            </div>
          </div>
          <form v-if="adding" class="form" @submit.prevent="addHost">
            <label>{{ t('Displayed name') }}<input v-model="adding.name" required maxlength="40" autocomplete="off"></label>
            <label>{{ t('SSH address') }}<input v-model="adding.target" required :placeholder="t('user@address')" autocomplete="off" spellcheck="false"></label>
            <button type="submit" class="btn main">{{ t('Add') }}</button><button type="button" class="btn quiet" @click="adding = null">{{ t('Cancel') }}</button>
          </form>
          <div v-else class="row"><div><b>{{ t('Another computer') }}</b><p>{{ t('It needs tmux, Python 3 and SSH access with a key, already opened once in a terminal.') }}</p></div>
            <button type="button" class="btn" @click="adding = { name: '', target: '' }">{{ t('Add') }}</button></div>
        </section>
        <section v-if="o.claude_app" class="group"><h2>{{ t('Claude app') }}</h2>
          <div class="row"><div><b>{{ t('A message for the app opens') }}</b><p>{{ t('Your text waits in its input box: you read it and send it there.') }}</p></div>
            <select :value="config.desktop" :aria-label="t('A message for the app opens')" @change="set({ desktop: $event.target.value })"><option v-for="[v, name] in [['chat', 'A new conversation'], ['code', 'A new Claude Code session'], ['off', 'Nothing: leave it out of the list']]" :key="v" :value="v">{{ t(name) }}</option></select></div>
        </section>
      </template>

      <template v-else-if="page === 'look'">
        <section class="group"><h2>{{ t('Theme of the dictation') }}</h2>
          <div class="themes"><div v-for="[v, name] in THEMES" :key="v" class="card"><button type="button" class="theme" :aria-pressed="config.material === v" @click="tryTheme(v, $event.currentTarget)"><img :src="pictures[`./themes/${v}-${inFrench ? 'fr' : 'en'}.webp`]" width="560" height="280" alt=""><span>{{ t(name) }}</span></button>
            <Transition name="play"><div v-if="played?.material === v" :key="plays" class="play" :class="{ seen: played.seen }" aria-hidden="true"><iframe :src="`/demo.html?theme=${v}&lang=${inFrench ? 'fr' : 'en'}`" :style="{ scale: played.scale }" width="740" height="370" tabindex="-1" @load="played.seen = true"></iframe></div></Transition></div></div>
        </section>
        <section v-if="o.screens.length > 1" class="group"><h2>{{ t('Place') }}</h2>
          <div class="row"><div><b>{{ t('Screen') }}</b><p>{{ config.screen ? t('Always there, unless an app fills this screen.') : t('On the main screen, next to the other one. If an app fills it, on the other screen.') }}</p></div>
            <div class="seg" role="group" :aria-label="t('Screen')"><button v-for="s in [{ id: '', name: t('Automatic') }, ...o.screens]" :key="s.id" type="button" :aria-pressed="config.screen === s.id" @click="set({ screen: s.id })">{{ s.name }}</button></div></div>
        </section>
      </template>

      <template v-else>
        <section class="group"><h2>{{ t('Startup') }}</h2>
          <div class="row"><div><b>{{ t('Start with Windows') }}</b><p>{{ t('stdvox waits in the notification area.') }}</p></div>
            <button type="button" class="switch" role="switch" :aria-checked="o.startup" :aria-label="t('Start with Windows')" @click="setStartup(!o.startup)"></button></div>
        </section>
        <section class="group"><h2>{{ t('Updates') }}</h2>
          <div class="row"><div><b>{{ updateTitle }}</b><p v-if="update.state === 'available' && update.notes" class="notes">{{ update.notes }}</p><p v-else-if="update.state === 'failed'" class="warn" role="alert">{{ update.error }}</p><p v-else>{{ t('Version {0} is installed.', o.version) }}</p></div>
            <button v-if="update.state === 'available'" type="button" class="btn main" @click="install">{{ t('Install and restart') }}</button>
            <button v-else type="button" class="btn" :disabled="['checking', 'downloading'].includes(update.state)" @click="lookForUpdate">{{ t('Look now') }}</button></div>
          <div class="row"><div><b>{{ t('Look for a new version every day') }}</b><p>{{ t('Asks GitHub for the last version number. Nothing is installed without your click.') }}</p></div>
            <button type="button" class="switch" role="switch" :aria-checked="config.updates" :aria-label="t('Look for a new version every day')" @click="set({ updates: !config.updates })"></button></div>
        </section>
        <section class="group"><h2>{{ t('Your data') }}</h2>
          <div class="row"><div><b>{{ t('Models and log') }}</b><p>{{ t('{0} of models. The log keeps durations and errors, never your words.', size(o.models.filter((m) => m.installed).reduce((n, m) => n + m.size, 0))) }}</p></div>
            <button type="button" class="btn" @click="ask('open_folder')">{{ t('Open the folder') }}</button></div>
          <div class="row"><div><b>{{ t('Original settings') }}</b><p>{{ t('Keeps the models, the languages, your own words and the computers you added.') }}</p></div>
            <div v-if="resetting" class="confirm"><button type="button" class="btn" @click="reset">{{ t('Restore') }}</button><button type="button" class="btn quiet" @click="resetting = false">{{ t('Cancel') }}</button></div>
            <button v-else type="button" class="btn" @click="resetting = true">{{ t('Restore') }}</button></div>
        </section>
        <section class="group"><h2>{{ t('About') }}</h2>
          <div class="row"><div><b>stdvox {{ o.version }}</b><p>{{ t('stdvox only goes online for the models you ask for, new versions, and the computers you added.') }}</p></div></div>
          <div class="row"><div><b>{{ t('Licenses') }}</b><p>{{ t('stdvox is free software, under the MIT license.') }}</p></div><button type="button" class="btn" @click="ask('open_licences')">{{ t('Read') }}</button></div>
        </section>
      </template>
    </main>
  </div>

  <div v-if="error" class="error" role="alert"><span>{{ error }}</span><button type="button" @click="error = ''">{{ t('Close') }}</button></div>
</template>
