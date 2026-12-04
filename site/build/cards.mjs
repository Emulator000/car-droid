#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The site's pictures that a browser draws for us: one 1200 x 630 social card per page and
 * language (its title over the brand's field and shapes), and the PNG icons (favicon, Apple touch
 * icon, the web manifest's). Rendered by headless Chrome and committed in site/public/, so a build
 * needs no browser. Run again when a title or the brand changes:
 * `node site/build/cards.mjs` (only missing cards) or `--all`.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { available, esc, tr, useLanguage } from './i18n.mjs';
import { LANGS } from './langs.mjs';
import { MONOGRAM_C, MONOGRAM_D, slugOf } from './layout.mjs';
import { translatedPages } from './pages.mjs';
import { englishPages } from './static-pages.mjs';

const siteDir = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const root = resolve(siteDir, '..');
const pub = join(siteDir, 'public');
const cards = join(pub, 'cards');
mkdirSync(cards, { recursive: true });
const tmp = mkdtempSync(join(tmpdir(), 'cardroid-cards-'));
const all = process.argv.includes('--all');
const chrome = process.env.CHROME ?? 'google-chrome';

const palette = JSON.parse(readFileSync(join(root, 'assets', 'brand', 'palettes.json'), 'utf8'));
const P = palette.palettes[palette.active];
const font = (f) => `file://${join(pub, 'fonts', f)}`;
const fontFaces = `
@font-face { font-family: U; src: url("${font('Unbounded-ExtraBold.woff2')}"); font-weight: 800; }
@font-face { font-family: U; src: url("${font('Unbounded-Bold.woff2')}"); font-weight: 700; }
@font-face { font-family: I; src: url("${font('InstrumentSans-Medium.woff2')}"); font-weight: 500; }`;
const markSvg = (size) => `<svg viewBox="6 18 88 64" width="${size}" height="${size * 64 / 88}"><path fill="${P.accent1}" d="${MONOGRAM_C}"/><path fill="${P.accent2}" d="${MONOGRAM_D}"/></svg>`;

function shoot(name, html, w, h, out, transparent = false) {
  const file = join(tmp, `${name}.html`);
  writeFileSync(file, html);
  const args = ['--headless=new', '--disable-gpu', '--hide-scrollbars', '--mute-audio', '--force-device-scale-factor=1', `--window-size=${w},${h}`, `--screenshot=${out}`];
  if (transparent) args.push('--default-background-color=00000000');
  // Fonts load from files; give them a moment before the picture is taken.
  args.push('--virtual-time-budget=2000', `file://${file}`);
  execFileSync(chrome, args, { stdio: 'ignore' });
}

/** A page's card in language [l]: Arabic's reads right to left, its shapes mirrored, the brand's lockup as it is. */
function card(title, sub, l) {
  const len = title.length;
  const size = len > 44 ? 62 : len > 30 ? 74 : 86;
  return `<!doctype html><html lang="${l.code}" dir="${l.rtl ? 'rtl' : 'ltr'}"><meta charset="utf-8"><style>${fontFaces}
html, body { margin: 0; width: 1200px; height: 630px; overflow: hidden; }
body { position: relative; box-sizing: border-box; padding: 72px 80px; background: ${P.field}; color: ${P.paper}; display: flex; flex-direction: column; justify-content: space-between; }
.disc { position: absolute; inset-inline-end: -110px; top: -170px; width: 470px; height: 470px; border-radius: 50%; background: ${P.accent2}; }
.drop { position: absolute; inset-inline-end: 250px; top: -160px; width: 190px; height: 390px; border-radius: 0 0 999px 999px; background: ${P.accent1}; }
.brand { position: relative; direction: ltr; align-self: flex-start; display: flex; align-items: center; gap: 18px; font: 700 34px/1 U; letter-spacing: -0.01em; }
h1 { position: relative; margin: 0; max-width: 16ch; font: 800 ${size}px/1.02 U; letter-spacing: -0.02em; }
p { position: relative; margin: 0; display: flex; justify-content: space-between; gap: 24px; font: 500 26px/1.3 I; color: ${P.accent2}; } p b { font-weight: 500; color: ${P.paper}; }
</style><div class="disc"></div><div class="drop"></div><div class="brand">${markSvg(64)}Car Droid</div><h1>${esc(title)}</h1><p><span>${esc(sub)}</span><b>cardroid.cc</b></p>`;
}

let n = 0;
for (const l of available()) {
  useLanguage(l);
  const pages = l.code === 'en' ? [...translatedPages(), ...englishPages().filter((p) => !p.noindex)] : translatedPages();
  for (const p of pages) {
    const out = join(cards, `${slugOf(p.path)}-${l.code}.png`);
    if (!all && existsSync(out)) continue;
    const title = tr(p.cardTitle ?? p.title);
    shoot(`${slugOf(p.path)}-${l.code}`, card(title, tr('Works with Android Auto. Free and open source.'), l), 1200, 630, out);
    n++;
  }
}
useLanguage(LANGS[0]);

// Icons: the app icon (the mark on the field's rounded square) at the sizes browsers ask for.
const icon = (size, bleed) => `<!doctype html><meta charset="utf-8"><style>html,body{margin:0;width:${size}px;height:${size}px;overflow:hidden;background:transparent}
.sq{width:${size}px;height:${size}px;border-radius:${bleed ? 0 : size * 0.22}px;background:${P.field};display:grid;place-items:center}</style><div class="sq">${markSvg(Math.round(size * 0.64))}</div>`;
for (const [name, size, bleed] of [['favicon-32.png', 32, false], ['apple-touch-icon.png', 180, true], ['icon-192.png', 192, false], ['icon-512.png', 512, false]]) {
  shoot(name, icon(size, bleed), size, size, join(pub, name), !bleed);
}
console.log(`rendered ${n} cards and the icons into ${pub}`);
