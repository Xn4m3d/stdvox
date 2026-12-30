// Builds the installer to publish: `node scripts/release.mjs "What is new"`. Compilers write the paths of the sources in the program,
// and with them the name of the account that builds: this takes them out, then checks that nothing is left.
import { execSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { resolve } from 'node:path';

const cargo = process.env.CARGO_HOME ?? resolve(homedir(), '.cargo');
const target = resolve('src-tauri/target');
const env = {
  ...process.env,
  // Replaces the flags of `.cargo/config.toml`, hence the first one. The separator lets a path hold a space.
  CARGO_ENCODED_RUSTFLAGS: ['-Ctarget-feature=+crt-static', ...[[homedir(), '~'], [resolve('.'), 'saywhere'], [cargo, 'cargo']].map(([from, to]) => `--remap-path-prefix=${from}=${to}`)].join('\x1f'),
  // The password of the signing key is only for the signature below, not for every build script of the dependencies.
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD: undefined,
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

// The installed apps only accept an update signed with the key of the project, which never enters the repository.
const key = resolve(homedir(), '.tauri/saywhere.key');
const version = /^version = "(.+)"/m.exec(readFileSync('src-tauri/Cargo.toml', 'utf8'))[1];
const file = `Saywhere_${version}_x64-setup.exe`;
const folder = 'src-tauri/target/release/bundle/nsis';
if (existsSync(key)) {
  execSync(`npx --no-install tauri signer sign -f "${key}" --app-version ${version} "${folder}/${file}"`, { stdio: ['ignore', 'ignore', 'inherit'], env: { ...process.env, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? '' } });
  writeFileSync(`${folder}/latest.json`, JSON.stringify({
    version,
    notes: process.argv[2] ?? '',
    pub_date: new Date().toISOString(),
    platforms: { 'windows-x86_64': { signature: readFileSync(`${folder}/${file}.sig`, 'utf8'), url: `https://github.com/Xn4m3d/saywhere/releases/download/v${version}/${file}` } },
  }, null, 2));
  console.log(`To publish in the release v${version}: ${file} and latest.json, from ${folder}`);
} else {
  console.log('No key to sign the update with: this installer works, but the installed apps will not find it.');
}
