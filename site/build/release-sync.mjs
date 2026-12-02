#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * Brings the published release's manifest into site/data/release.json, which the download page
 * lists. Either from a file (the dist/release.json contrib/release/build.sh writes):
 *   node site/build/release-sync.mjs dist/release.json
 * or from the latest GitHub release, where release.json is attached beside the files:
 *   node site/build/release-sync.mjs --github
 * The manifest is checked (each file with a kind, an OS and a SHA-256) before it is written.
 */
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const out = join(dirname(fileURLToPath(import.meta.url)), '..', 'data', 'release.json');
const arg = process.argv[2];
if (!arg) {
  console.error('usage: release-sync.mjs <release.json> | --github');
  process.exit(2);
}

let text;
if (arg === '--github') {
  const url = 'https://github.com/Emulator000/car-droid/releases/latest/download/release.json';
  const res = await fetch(url, { headers: { 'User-Agent': 'cardroid-site-build' } });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  text = await res.text();
} else {
  text = readFileSync(arg, 'utf8');
}
const m = JSON.parse(text);
if (!m.version || !Array.isArray(m.files) || !m.files.length) throw new Error('the manifest has no version or no files');
for (const f of m.files) {
  if (!/^[0-9a-f]{64}$/.test(f.sha256 ?? '')) throw new Error(`${f.name}: no valid SHA-256`);
  if (!['app', 'flasher', 'tools'].includes(f.kind)) throw new Error(`${f.name}: unknown kind ${f.kind}`);
  if (!['android', 'linux', 'windows', 'macos'].includes(f.os)) throw new Error(`${f.name}: unknown OS ${f.os}`);
  if (!Number.isInteger(f.size) || f.size <= 0) throw new Error(`${f.name}: no size`);
}
writeFileSync(out, `${JSON.stringify(m, null, 2)}\n`);
console.log(`site/data/release.json: ${m.version}, ${m.files.length} files`);
