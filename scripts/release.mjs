// Builds the installer to publish: `node scripts/release.mjs`. Compilers write the paths of the sources in the program,
// and with them the name of the account that builds: this takes them out, then checks that nothing is left.
import { execSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { resolve } from 'node:path';

const cargo = process.env.CARGO_HOME ?? resolve(homedir(), '.cargo');
const target = resolve('src-tauri/target');
const env = {
  ...process.env,
  // Replaces the flags of `.cargo/config.toml`, hence the first one. The separator lets a path hold a space.
  CARGO_ENCODED_RUSTFLAGS: ['-Ctarget-feature=+crt-static', ...[[homedir(), '~'], [resolve('.'), 'saywhere'], [cargo, 'cargo']].map(([from, to]) => `--remap-path-prefix=${from}=${to}`)].join('\x1f'),
  // Read by the C++ compiler, whatever starts it.
  CL: [cargo, target].map((folder) => `/d1trimfile:"${folder}\\\\"`).join(' '),
};
execSync('npx --no-install tauri build --no-sign', { stdio: 'inherit', env });

const program = readFileSync('src-tauri/target/release/saywhere.exe');
const found = [homedir(), `\\Users\\${userInfo().username}`, `/Users/${userInfo().username}`]
  .filter((text) => ['latin1', 'utf16le'].some((as) => program.includes(Buffer.from(text, as))));
if (found.length) {
  console.error(`The program still holds: ${found.join(', ')}`);
  process.exit(1);
}
// The C++ library must be inside: a new Windows does not have it.
if (/(MSVCP|VCRUNTIME)140[^\0]*\.dll/i.test(program.toString('latin1'))) {
  console.error('The program needs the Visual C++ library, which is not on every PC.');
  process.exit(1);
}
console.log('No personal path in the program, and nothing to install beside it.');
