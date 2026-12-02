// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The site in more than English. Copy is written once, in English, inline in pages.mjs and
 * layout.mjs; every sentence a person reads goes through `t` (plain text, escaped) or `th`
 * (a sentence that carries a little markup: links, <strong>, <code>). Each looks the English up in
 * the table of the language being built (site/i18n/<code>.json) and falls back to English.
 *
 * Keyed by the English itself rather than by names, so the pages read as the site reads. The cost:
 * changing an English sentence drops its translations until they are written again. check.mjs
 * names every string a table lacks, so that never ships silently.
 */
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { LANGS } from './langs.mjs';

const here = dirname(fileURLToPath(import.meta.url));
export const I18N_DIR = join(here, '..', 'i18n');

let lang = LANGS[0];
let table = null;
let seen = null;

const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
/** Text into markup as it is: names, commands, hashes that stay the same in every language. */
export const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ESC[c]);

export function useLanguage(l) {
  lang = l;
  const file = join(I18N_DIR, `${l.code}.json`);
  table = l.code === 'en' || !existsSync(file) ? null : JSON.parse(readFileSync(file, 'utf8'));
}

export const language = () => lang;

/** Records every English string asked for while `set` is given (extract.mjs). */
export function collect(set) {
  seen = set;
}

function lookup(s) {
  if (seen) seen.add(s);
  if (!table) return s;
  const v = table[s];
  return typeof v === 'string' && v.length ? v : s;
}

/** A sentence in the current language, escaped for markup. `{name}` placeholders are filled from `vars`. */
export function t(s, vars) {
  return fill(esc(lookup(s)), vars, esc);
}

/** A sentence with markup of its own (the tables keep the same tags), not escaped. */
export function th(s, vars) {
  return fill(lookup(s), vars, (v) => v);
}

/** The raw translated text (for attributes built elsewhere, JSON-LD, the manifest). */
export function tr(s, vars) {
  return fill(lookup(s), vars, (v) => v);
}

function fill(s, vars, conv) {
  if (!vars) return s;
  return s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? conv(String(vars[k])) : m));
}

/** The languages with a table (English always). */
export const available = () => LANGS.filter((l) => l.code === 'en' || existsSync(join(I18N_DIR, `${l.code}.json`)));
