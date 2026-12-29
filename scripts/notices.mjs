// Writes THIRD-PARTY-NOTICES.txt from what the app is really built with: `node scripts/notices.mjs`, after a change of
// dependencies. Needs cargo in the PATH and `npm ci` done.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const IS_LICENCE = /^(licen[cs]e|copying|notice|copyright|unlicense|third[-_]party[-_]licen[cs]es)/i;
const texts = (folder) =>
  readdirSync(folder, { withFileTypes: true })
    .filter((f) => f.isFile() && IS_LICENCE.test(f.name))
    .map((f) => readFileSync(join(folder, f.name), 'utf8').replace(/\r\n/g, '\n').trim());

const cargo = (...args) => execFileSync('cargo', [...args, '--manifest-path', 'src-tauri/Cargo.toml'], { encoding: 'utf8', maxBuffer: 1 << 28 });
const metadata = JSON.parse(cargo('metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'));
const linked = new Set(
  cargo('tree', '--locked', '--target', 'x86_64-pc-windows-msvc', '-e', 'normal,no-proc-macro', '--prefix', 'none', '--format', '{p}')
    .split('\n').map((line) => line.split(' ').slice(0, 2).join(' v').replace('vv', 'v')).filter(Boolean),
);

const parts = metadata.packages
  .filter((p) => p.source && linked.has(`${p.name} v${p.version}`))
  .map((p) => {
    const folder = dirname(p.manifest_path);
    const inside = ['ggml', 'src/third_party/miniz', 'src/third_party/silero_vad'].map((f) => join(folder, f)).filter((f) => existsSync(f));
    return { name: `${p.name} ${p.version}`, licence: p.license ?? 'see the text', url: p.repository, texts: [folder, ...inside].flatMap(texts) };
  });
const lock = JSON.parse(readFileSync('package-lock.json', 'utf8')).packages;
for (const [folder, p] of Object.entries(lock)) {
  if (!folder || p.dev || p.optional) continue;
  const own = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'));
  parts.push({ name: `${own.name} ${own.version}`, licence: own.license, url: own.repository?.url, texts: texts(folder) });
}
// Their packages forget it: these copies come from their repositories.
for (const part of parts.filter((p) => !p.texts.length)) {
  const copy = `scripts/licences/${part.name.split(' ')[0]}.txt`;
  if (existsSync(copy)) part.texts.push(readFileSync(copy, 'utf8').replace(/\r\n/g, '\n').trim());
}
parts.sort((a, b) => a.name.localeCompare(b.name, 'en'));

const byText = new Map();
for (const part of parts) for (const text of part.texts) byText.set(text, [...(byText.get(text) ?? []), part.name]);
const line = '='.repeat(80);
const models = readFileSync('scripts/licences/models.txt', 'utf8').trim();
writeFileSync('THIRD-PARTY-NOTICES.txt', `${[
  'Saywhere is under the MIT licence (see LICENSE). It is built with the software below,\nand downloads the speech models below when the user asks for them.',
  `${line}\nSpeech models and sounds\n${line}\n\n${models}`,
  `${line}\nSoftware\n${line}\n\n${parts.map((p) => `${p.name} (${p.licence})${p.url ? `\n  ${p.url}` : ''}`).join('\n')}`,
  ...[...byText].map(([text, names]) => `${line}\n${names.join(', ')}\n${line}\n\n${text}`),
].join('\n\n')}\n`);
console.log(`${parts.length} components, ${byText.size} texts`);
const without = parts.filter((p) => !p.texts.length).map((p) => p.name);
if (without.length) {
  console.error(`No licence text for: ${without.join(', ')}. Add it to scripts/licences.`);
  process.exit(1);
}
