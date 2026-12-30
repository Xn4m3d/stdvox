// The preview of the settings: the real overlay, fed with a short dictation that nobody spoke.
import { createApp, h, shallowRef } from 'vue';
import App from './App.vue';
import { inFrench } from './lang.js';
import night from './themes/behind-night.webp';
import sunset from './themes/behind-sunset.webp';
import './style.css';
import './demo.css';

const wanted = new URLSearchParams(location.search);
const material = wanted.get('theme');
const french = wanted.get('lang') === 'fr';
inFrench.value = french;

const SESSIONS = french
  ? [['Page de paiement', 'idle'], ['Import de recettes', 'busy'], ['Capteurs du jardin', 'idle'], ['Appli Claude', 'app']]
  : [['Checkout page', 'idle'], ['Recipe importer', 'busy'], ['Garden sensors', 'idle'], ['Claude app', 'app']];
const text = french ? 'Affiche la date de livraison avant le paiement, et garde-la visible sur téléphone.' : 'Show the delivery date before the payment, and keep it visible on phones.';
const rows = (chosen) => SESSIONS.map(([name, state], i) => ({ sid: name, name, host: '', state, selected: i === chosen, hint: false }));
const REST = {
  phase: 'rest', open: false, peek: false, playing: false, game: false, rows: rows(-1), text: '', message: '', trouble: false, ready: false, hold: true, can_cancel: true,
  voice: true, send_word: french ? 'envoyer' : 'send', cancel_word: french ? 'annuler' : 'cancel', next_word: french ? 'suivant' : 'next', french, unheard: '', recent: [],
  copied: null, side: 'right', material,
};
const proposal = (chosen) => ({ ...REST, phase: 'proposal', open: true, rows: rows(chosen), text });
const MOMENTS = [
  [400, { ...REST, phase: 'listening', open: true, ready: true }],
  [2600, { ...REST, phase: 'thinking', open: true }],
  [2750, proposal(0)],
  [3900, proposal(1)],
  [4600, proposal(2)],
  [5700, REST],
];
const ENDS = 6400;

const behind = document.getElementById('behind');
behind.src = ['soap', 'glass'].includes(material) ? sunset : night;
await behind.decode();

/** The picture that the see-through themes look at, as the app gives it: width, height, then BGRA rows. */
function picture() {
  const canvas = new OffscreenCanvas(behind.width, behind.height);
  const pen = canvas.getContext('2d');
  pen.drawImage(behind, 0, 0);
  const { data } = pen.getImageData(0, 0, canvas.width, canvas.height);
  for (let i = 0; i < data.length; i += 4) [data[i], data[i + 2]] = [data[i + 2], data[i]];
  const all = new Uint8Array(8 + data.length);
  new Uint32Array(all.buffer, 0, 2).set([canvas.width, canvas.height]);
  all.set(data, 8);
  return all.buffer;
}
const seen = picture();

const view = shallowRef(REST);
/** A voice: phrases, breaths, never twice the same height. */
const loud = (s) => (0.3 + 0.5 * Math.abs(Math.sin(s * 7.3) * Math.cos(s * 2.9)) + 0.25 * Math.abs(Math.sin(s * 17))) * (Math.sin(s * 2.1) > -0.86 ? 1 : 0.15);
async function ask(command) {
  if (command === 'behind') return seen;
  if (command === 'voice') return view.value.phase === 'listening' ? loud(performance.now() / 1000) : 0;
  return null;
}
createApp({ render: () => h(App, { view: view.value, ask }) }).mount('#app');
for (const [at, next] of MOMENTS) setTimeout(() => { view.value = next; }, at);
setTimeout(() => { parent.postMessage('demo ends', location.origin); }, ENDS);
