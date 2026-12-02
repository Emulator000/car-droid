#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The site's checks (`node --test site/build/check.mjs`, or `node site/build/check.mjs --strings`
 * to write site/i18n/source.json, the list every translation covers):
 * every language's table covers every string, the copy keeps the house rules, every link and
 * picture inside the site resolves, every page has its social card, structured data parses, and
 * "Android Auto" never stands in a headline of ours.
 */
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from './build.mjs';
import { I18N_DIR, available, collect, t, th, useLanguage } from './i18n.mjs';
import { MODES } from './demo.mjs';
import { LANGS } from './langs.mjs';
import { shell } from './layout.mjs';
import { translatedPages } from './pages.mjs';

const siteDir = resolve(dirname(fileURLToPath(import.meta.url)), '..');

/** Every English string the translated pages and the shell ask for. */
export function sourceStrings() {
  const seen = new Set();
  useLanguage(LANGS[0]);
  collect(seen);
  for (const p of translatedPages()) shell(p, { sprite: '' });
  // Strings a page asks for only in some states: the other languages' offers, the demo's tabs
  // whose pictures may not exist yet.
  for (const s of ['This page is also in English.', 'Read it in English', 'No, thanks', 'Language', 'What the car shows',
    'Version {v}, released {date}.', 'The APK is signed with the certificate whose SHA-256 fingerprint is:',
    'Add to Obtainium', 'Obtainium installs each new version from the GitHub releases as it comes out, signed with the same certificate.',
    'Copy the SHA-256 checksum', 'Works with Android Auto. Free and open source.',
    'Download for Android', 'Get the app', 'Follow the releases',
    // The consent banner, in builds with Analytics only (layout.mjs).
    'Cookies', 'This site uses cookies to measure visits and improve its pages, only if you accept.',
    'Reject', 'Accept', 'Cookie settings']) t(s);
  th('Not part of this release. <a href="{repo}/releases">All releases</a>');
  th('The first public release is being prepared. <a href="{repo}/releases">Watch the releases on GitHub</a> to hear when it lands, or <a href="{repo}#building">build it from the source code</a> today.');
  for (const p of translatedPages()) if (p.cardTitle) t(p.cardTitle); // the social cards' words
  for (const [, label, alt] of MODES) { t(label); t(alt); }
  collect(null);
  // The offers in other languages are asked for while building each page.
  return [...seen].sort();
}

if (process.argv.includes('--strings')) {
  const list = sourceStrings();
  writeFileSync(join(I18N_DIR, 'source.json'), `${JSON.stringify(list, null, 1)}\n`);
  console.log(`${list.length} strings in site/i18n/source.json`);
} else {
  const strings = sourceStrings();

  test('every language table covers every string, with the same placeholders and tags', () => {
    for (const l of LANGS.slice(1)) {
      const file = join(I18N_DIR, `${l.code}.json`);
      if (!existsSync(file)) continue;
      const table = JSON.parse(readFileSync(file, 'utf8'));
      const missing = strings.filter((s) => typeof table[s] !== 'string' || !table[s].trim());
      assert.deepEqual(missing, [], `${l.code} lacks ${missing.length} strings`);
      for (const s of strings) {
        const shape = (x) => [...x.matchAll(/\{\w+\}|<\/?[a-z]+/g)].map((m) => m[0]).sort().join(' ');
        assert.equal(shape(table[s]), shape(s), `${l.code}: placeholders or tags differ in "${s}"`);
      }
    }
  });

  test('the English copy keeps the house rules', () => {
    for (const s of strings) {
      assert.ok(!s.includes('—'), `em dash in "${s}"`);
      assert.ok(!/!(\s|$)/.test(s), `exclamation mark in "${s}"`);
    }
  });

  test('the built site resolves its links, pictures, cards and structured data', () => {
    const dir = mkdtempSync(join(tmpdir(), 'cardroid-site-'));
    build(dir);
    const files = [];
    const walk = (d) => { for (const e of readdirSync(d, { withFileTypes: true })) { const p = join(d, e.name); if (e.isDirectory()) walk(p); else if (p.endsWith('.html')) files.push(p); } };
    walk(dir);
    assert.ok(files.length >= 10);
    for (const f of files) {
      const html = readFileSync(f, 'utf8');
      for (const m of html.matchAll(/(?:href|src)="(\/[^"#?]*)/g)) {
        const p = m[1];
        const target = p.endsWith('/') ? join(dir, p, 'index.html') : join(dir, p);
        assert.ok(existsSync(target), `${f.slice(dir.length)} links to missing ${p}`);
      }
      for (const m of html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)) JSON.parse(m[1]);
      const card = /property="og:image" content="https:\/\/cardroid\.cc(\/cards\/[^"]+)"/.exec(html)?.[1];
      assert.ok(card && existsSync(join(siteDir, 'public', card)), `${f.slice(dir.length)} has no social card (run site/build/cards.mjs)`);
      for (const m of html.matchAll(/<h[12][^>]*>([\s\S]*?)<\/h[12]>/g)) {
        if (f.includes('/legal/') || f.includes('/manual/')) continue; // they name the app's modes as the app does
        assert.ok(!/Android Auto/.test(m[1]), `"Android Auto" in a headline of ${f.slice(dir.length)}: ${m[1]}`);
      }
    }
    assert.ok(existsSync(join(dir, 'llms.txt')) && existsSync(join(dir, 'sitemap.xml')) && existsSync(join(dir, 'index.md')));
  });

  test('every language listed has a table, so no page is half translated', () => {
    assert.equal(available().length, LANGS.length, `languages without a table: ${LANGS.filter((l) => !available().includes(l)).map((l) => l.code).join(', ')}`);
  });
}
