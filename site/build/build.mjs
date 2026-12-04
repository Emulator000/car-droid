#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * Builds cardroid.cc into site/dist/ (or the folder given): one HTML file per page and language,
 * one stylesheet (the brand's web/tokens.css, the fonts, site.css), one script, the icon sprite
 * inline, the pages as Markdown with llms.txt and llms-full.txt, a sitemap with every language,
 * robots.txt, the web manifest and the host's headers (Cloudflare Pages' _headers format, with a
 * content security policy that allows only this site). No bundler and no dependencies: Node 22.
 */
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { available, useLanguage } from './i18n.mjs';
import { LANGS, TRANSLATED, pathIn } from './langs.mjs';
import { REPO, SITE, THEME_SCRIPT_HASH, shell } from './layout.mjs';
import { htmlToMd } from './md.mjs';
import { translatedPages } from './pages.mjs';
import { loadRelease } from './release.mjs';
import { adsTxt, cspExtra } from './analytics.mjs';
import { englishPages } from './static-pages.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const siteDir = resolve(here, '..');
const root = resolve(siteDir, '..');
const out = resolve(process.argv[2] ?? join(siteDir, 'dist'));

const hash = (s) => createHash('sha256').update(s).digest('hex').slice(0, 10);

export function build(dir = out) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  cpSync(join(siteDir, 'public'), dir, { recursive: true });

  const css = [
    `/* Car Droid's brand tokens, generated from assets/brand (web/tokens.css). */\n${readFileSync(join(root, 'web', 'tokens.css'), 'utf8')}`,
    readFileSync(join(siteDir, 'src', 'fonts.css'), 'utf8'),
    readFileSync(join(siteDir, 'src', 'site.css'), 'utf8'),
  ].join('\n');
  writeFileSync(join(dir, 'site.css'), css);
  const js = readFileSync(join(siteDir, 'src', 'site.js'), 'utf8');
  writeFileSync(join(dir, 'site.js'), js);
  const versions = { cssVersion: hash(css), jsVersion: hash(js) };
  const sprite = readFileSync(join(siteDir, 'src', 'icons.svg'), 'utf8').replace(/<!--[\s\S]*?-->\n?/g, '');
  writeFileSync(join(dir, 'favicon.svg'), readFileSync(join(root, 'assets', 'brand', 'icon.svg'), 'utf8').replace(/<!--[\s\S]*?-->\s*/g, ''));

  const written = []; // [lang, path, file, html]
  const write = (lang, page) => {
    const html = shell({ ...page, ...versions }, { sprite });
    const at = page.path.endsWith('.html') ? page.path : pathIn(lang, page.path);
    const file = at.endsWith('.html') ? join(dir, at) : join(dir, at, 'index.html');
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, keepNames(html));
    written.push({ lang, page, at, html });
  };

  const langs = available();
  for (const l of langs) {
    useLanguage(l);
    for (const p of translatedPages()) write(l, p);
  }
  useLanguage(LANGS[0]);
  for (const p of englishPages()) write(LANGS[0], p);

  // The pages as Markdown (English), llms.txt and llms-full.txt.
  const mdOf = (w) => {
    const main = /<main id="main">([\s\S]*)<\/main>/.exec(w.html)[1];
    return `# ${w.page.title.replace(/&#39;/g, "'")}\n\n> ${w.page.description}\n\n${htmlToMd(main, SITE)}\n`;
  };
  const english = written.filter((w) => w.lang.code === 'en' && !w.page.noindex);
  const mdFile = (path) => (path === '/' ? '/index.md' : `${path.replace(/\/$/, '')}.md`);
  for (const w of english) writeFileSync(join(dir, mdFile(w.page.path)), mdOf(w));
  // The manual's Markdown is MANUAL.md itself, its one source, whole.
  writeFileSync(join(dir, 'manual.md'), readFileSync(join(root, 'MANUAL.md'), 'utf8'));
  const describe = (w) => `- [${w.page.title}](${SITE}${mdFile(w.page.path)}): ${w.page.description}`;
  writeFileSync(join(dir, 'llms.txt'), `# Car Droid

> Car Droid is a free, open-source Android app (GPL-3.0-or-later) that shows any app on an Android phone, the web and streaming services on a car's screen, with touch. It works with Android Auto over USB or wireless, needs Android 11 or newer and no root. Two ways: inside Android Auto (Car Droid is one of Android Auto's apps and draws in its map area; only the app is needed), or full screen with a "Car Droid key": a supported wireless Android Auto adapter (today the smartBox) flashed once with Car Droid Flasher for Windows, macOS or Linux. Video pauses while the car moves; passenger mode is off by default. Not affiliated with Google.

Each page is also available as Markdown at the address below. The manual is the most complete reference for setup and use.

## Pages

${english.map(describe).join('\n')}

## Project

- [Source code on GitHub](${REPO}): Rust (car emulator, key agent, key tool, flasher) and Kotlin (the Android app).
- [Releases](${REPO}/releases): the APK, Car Droid Flasher and desk tools, with SHA-256 checksums.
- [Report a problem](${REPO}/issues)

## Translations

${langs.length > 1 ? `The home, how it works, safety, download and FAQ pages are also in ${langs.filter((l) => l.code !== 'en').map((l) => `${l.name} (${SITE}/${l.dir}/)`).join(', ')}.` : 'The pages are in English.'}
`);
  writeFileSync(join(dir, 'llms-full.txt'), english.map((w) => (w.page.path === '/manual/' ? `${readFileSync(join(root, 'MANUAL.md'), 'utf8')}\nSource: ${SITE}/manual/\n` : `${mdOf(w)}\nSource: ${SITE}${w.page.path}\n`)).join('\n---\n\n'));

  // Sitemap with each page's languages (no lastmod: a build date is not a change date).
  const urls = written.filter((w) => !w.page.noindex).map((w) => {
    const alts = TRANSLATED.includes(w.page.path)
      ? [...langs.map((x) => `<xhtml:link rel="alternate" hreflang="${x.code}" href="${SITE}${pathIn(x, w.page.path)}"/>`), `<xhtml:link rel="alternate" hreflang="x-default" href="${SITE}${w.page.path}"/>`].join('')
      : '';
    return `<url><loc>${SITE}${w.at}</loc>${alts}</url>`;
  });
  writeFileSync(join(dir, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls.join('\n')}\n</urlset>\n`);
  writeFileSync(join(dir, 'robots.txt'), `User-agent: *\nAllow: /\n\nSitemap: ${SITE}/sitemap.xml\n`);

  writeFileSync(join(dir, 'site.webmanifest'), `${JSON.stringify({
    name: 'Car Droid', short_name: 'Car Droid', start_url: '/', display: 'browser', background_color: '#2B2F38', theme_color: '#2B2F38',
    icons: [{ src: '/icon-192.png', sizes: '192x192', type: 'image/png' }, { src: '/icon-512.png', sizes: '512x512', type: 'image/png' }, { src: '/favicon.svg', sizes: 'any', type: 'image/svg+xml' }],
  }, null, 2)}\n`);

  // Headers: a strict policy (one inline script, by its hash; no third parties, except Google
  // Analytics's own addresses when the build has a measurement ID: loaded only after consent).
  const extra = cspExtra();
  const src = (own, more) => [own, ...more].join(' ');
  const csp = [
    "default-src 'self'", src(`script-src 'self' '${THEME_SCRIPT_HASH}'`, extra.script), "style-src 'self'", src("img-src 'self' data:", extra.img), "font-src 'self'",
    "media-src 'self'", src("connect-src 'self'", extra.connect), "frame-ancestors 'none'", "base-uri 'self'", "form-action 'self'", 'upgrade-insecure-requests',
  ].join('; ');
  const ads = adsTxt();
  if (ads) writeFileSync(join(dir, 'ads.txt'), ads);
  writeFileSync(join(dir, '_headers'), `/*
  Content-Security-Policy: ${csp}
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  Permissions-Policy: camera=(), microphone=(), geolocation=(), interest-cohort=()
  Strict-Transport-Security: max-age=63072000; includeSubDomains; preload
  Cross-Origin-Opener-Policy: same-origin

/fonts/*
  Cache-Control: public, max-age=31536000, immutable
/media/*
  Cache-Control: public, max-age=604800
/cards/*
  Cache-Control: public, max-age=604800
/*.md
  Content-Type: text/markdown; charset=utf-8
/llms.txt
  Content-Type: text/plain; charset=utf-8
/llms-full.txt
  Content-Type: text/plain; charset=utf-8
`);
  // Old or shared addresses.
  writeFileSync(join(dir, '_redirects'), `/pt-BR/* /pt-br/:splat 301\n/zh-CN/* /zh-cn/:splat 301\n/manual.html /manual/ 301\n/github ${REPO} 302\n/releases ${REPO}/releases 302\n`);

  const missing = [...new Set(written.flatMap((w) => [...w.html.matchAll(/(?:src|href)="(\/(?:media|cards)\/[^"?#]+)"/g)].map((m) => m[1])))].filter((p) => !existsSync(join(dir, p)));
  return { pages: written.length, missing };
}

// Product names never break across lines ("Car" at the end of one line, "Droid" at the start of the
// next): in the visible text of the page's body their spaces become no-break spaces. Tags and their
// attributes, scripts, styles and the head (titles, descriptions, JSON-LD) keep plain spaces.
const NAMES = ['Car Droid', 'Android Auto', 'Google Play', 'Google Maps'];
const NAME_RE = new RegExp(NAMES.join('|'), 'g');
export function keepNames(html) {
  const at = html.indexOf('<body');
  if (at < 0) return html;
  const body = html.slice(at).split(/(<script[\s\S]*?<\/script>|<style[\s\S]*?<\/style>|<[^>]*>)/);
  return html.slice(0, at) + body.map((part, i) => (i % 2 ? part : part.replace(NAME_RE, (m) => m.replace(' ', '\u00a0')))).join('');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  await loadRelease();
  const r = build();
  console.log(`built ${r.pages} pages into ${out}`);
  if (r.missing.length) console.warn(`missing media (${r.missing.length}): ${r.missing.join(', ')}`);
}
