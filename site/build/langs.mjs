// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The site's languages and which pages are translated. English is written inline in pages.mjs;
 * every other language is a table in site/i18n/<code>.json from each English string to its
 * version (i18n.mjs). The legal pages and the manual stay in English in every language: the
 * English text governs, and MANUAL.md is the manual's one source.
 */
export const LANGS = [
  { code: 'en', dir: '', name: 'English', og: 'en_US' },
  { code: 'it', dir: 'it', name: 'Italiano', og: 'it_IT' },
  { code: 'es', dir: 'es', name: 'Español', og: 'es_ES' },
  { code: 'pt-BR', dir: 'pt-br', name: 'Português (Brasil)', og: 'pt_BR' },
  { code: 'fr', dir: 'fr', name: 'Français', og: 'fr_FR' },
  { code: 'de', dir: 'de', name: 'Deutsch', og: 'de_DE' },
  { code: 'zh-CN', dir: 'zh-cn', name: '简体中文', og: 'zh_CN' },
  { code: 'ja', dir: 'ja', name: '日本語', og: 'ja_JP' },
  // Read right to left: the pages say so (dir="rtl"), and site.css lays out by start and end.
  { code: 'ar', dir: 'ar', name: 'العربية', og: 'ar_AR', rtl: true },
];

/** The pages built in every language; the rest are English everywhere. */
export const TRANSLATED = ['/', '/how-it-works/', '/safety/', '/download/', '/faq/'];

export const isTranslated = (path) => TRANSLATED.includes(path);

/** A page's address in a language: `/safety/` is `/it/safety/` in Italian; English-only pages stay put. */
export function pathIn(lang, path) {
  if (!lang.dir || !isTranslated(path)) return path;
  return `/${lang.dir}${path}`;
}

export const langByCode = (code) => LANGS.find((l) => l.code.toLowerCase() === String(code ?? '').toLowerCase()) ?? null;
