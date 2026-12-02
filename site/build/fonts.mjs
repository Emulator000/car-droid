#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The brand's fonts for the site: assets/brand/fonts/*.ttf (SIL OFL 1.1) subset to the Latin
 * the site's languages use and compressed to WOFF2, in site/public/fonts/ (committed, so a build
 * needs no Python). Run again when the brand's fonts change: `node site/build/fonts.mjs`.
 * Needs Python with fontTools and brotli (`pip install fonttools brotli`).
 */
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const src = join(root, 'assets', 'brand', 'fonts');
const out = join(root, 'site', 'public', 'fonts');
mkdirSync(out, { recursive: true });

// Basic Latin, Latin-1, Latin Extended-A, general punctuation, currency, arrows used in copy.
const unicodes = 'U+0020-007E,U+00A0-00FF,U+0100-017F,U+0131,U+0152-0153,U+02BC,U+02C6,U+02DA,U+02DC,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215';
const files = [
  'Unbounded-Medium', 'Unbounded-Bold', 'Unbounded-ExtraBold',
  'InstrumentSans-Regular', 'InstrumentSans-Medium', 'InstrumentSans-SemiBold',
];
for (const f of files) {
  execFileSync('python3', ['-m', 'fontTools.subset', join(src, `${f}.ttf`), `--unicodes=${unicodes}`,
    '--layout-features=kern,liga,calt,ccmp,locl,mark,mkmk,tnum,case', '--flavor=woff2', `--output-file=${join(out, `${f}.woff2`)}`], { stdio: 'inherit' });
}
copyFileSync(join(src, 'OFL-Unbounded.txt'), join(out, 'OFL-Unbounded.txt'));
copyFileSync(join(src, 'OFL-InstrumentSans.txt'), join(out, 'OFL-InstrumentSans.txt'));
console.log(`fonts written to ${out}`);
