// Checks a signature the way an installed app will: `node scripts/check-signature.mjs <file> <file.sig> <public key file | tauri.conf.json> [version]`.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';

const [file, signature, source, version] = process.argv.slice(2);
const fail = (why) => { console.error(`Bad signature: ${why}`); process.exit(1); };
const lines = (text) => Buffer.from(text.trim(), 'base64').toString('utf8').split(/\r?\n/);

const text = readFileSync(source, 'utf8');
const key = Buffer.from(lines(source.endsWith('.json') ? JSON.parse(text).plugins.updater.pubkey : text)[1], 'base64');
const [, body, comment, seal] = lines(readFileSync(signature, 'utf8'));
const signed = Buffer.from(body, 'base64');
if (key.length !== 42 || signed.length !== 74) fail('unexpected format');
if (!key.subarray(2, 10).equals(signed.subarray(2, 10))) fail('made with another key');

// Ed25519 public key: a fixed DER header, then the 32 bytes.
const ed25519 = createPublicKey({ key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), key.subarray(10)]), format: 'der', type: 'spki' });
const content = readFileSync(file);
const prehashed = signed.subarray(0, 2).toString() === 'ED';
if (!verify(null, prehashed ? createHash('blake2b512').update(content).digest() : content, ed25519, signed.subarray(10))) fail('the file does not match');

const trusted = comment.replace(/^trusted comment: /, '');
if (!verify(null, Buffer.concat([signed.subarray(10), Buffer.from(trusted)]), ed25519, Buffer.from(seal, 'base64'))) fail('the comment does not match');
if (version && !trusted.split('\t').includes(`version:${version}`)) fail(`not bound to version ${version} (${trusted})`);
console.log(`Good signature. ${trusted}`);
