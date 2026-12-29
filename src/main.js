import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createApp, h, shallowRef } from 'vue';
import App from './App.vue';
import { inFrench } from './lang.js';
import './style.css';

const view = shallowRef(null);
const show = (next) => { inFrench.value = next.french; view.value = next; };
createApp({ render: () => (view.value ? h(App, { view: view.value }) : null) }).mount('#app');

await listen('view', (event) => { show(event.payload); });
if (!view.value) { const latest = await invoke('latest'); if (latest) show(latest); }
