import { ref } from 'vue';
import french from './fr.js';

/** Set by the app, which knows what the user or Windows wants. */
export const inFrench = ref(false);

/** The text in the language of the interface; {0}, {1}… are replaced with the values that follow. */
export const t = (text, ...values) => ((inFrench.value && french[text]) || text).replace(/\{(\d)\}/g, (_, i) => values[i]);
