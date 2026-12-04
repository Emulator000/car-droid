// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The shell every page of cardroid.cc shares: the metadata (title, description, canonical, the
 * same page in every language, Open Graph and Twitter cards, structured data), the header with
 * the theme and language pickers, and the footer with the legal notice.
 */
import { createHash } from 'node:crypto';
import { esc, t, tr, language, available, useLanguage } from './i18n.mjs';
import { LANGS, isTranslated, pathIn } from './langs.mjs';
import { release } from './release.mjs';
import { SITE_CONFIG } from './analytics.mjs';

export const SITE = 'https://cardroid.cc';
export const REPO = 'https://github.com/Emulator000/car-droid';

/** The CD monogram on its 100-unit grid (cardroid_brand::MONOGRAM_C / MONOGRAM_D). */
export const MONOGRAM_C = 'M48 18H38A32 32 0 0 0 38 82H48V70H38A20 20 0 0 1 38 30H48Z';
export const MONOGRAM_D = 'M54 18H62A32 32 0 0 1 62 82H54Z';
export const mark = (cls = 'mark') => `<svg class="${cls}" viewBox="6 18 88 64" aria-hidden="true" focusable="false"><path class="mark__c" d="${MONOGRAM_C}"/><path class="mark__d" d="${MONOGRAM_D}"/></svg>`;
export const icon = (name, cls = 'icon') => `<svg class="${cls}" aria-hidden="true" focusable="false"><use href="#i-${name}"/></svg>`;

/**
 * The consent banner, when the build has Google Analytics: nothing is loaded from Google before a
 * yes (site.js). Both answers are buttons of the same weight; the footer's Cookie settings opens it
 * again.
 */
function consentBanner() {
  if (!SITE_CONFIG.gaId) return '';
  return `<div class="consent" id="consent" role="region" aria-label="${t('Cookies')}" hidden>
  <p>${t('This site uses cookies to measure visits and improve its pages, only if you accept.')} <a href="/privacy/">${t('Privacy')}</a></p>
  <div class="consent__actions"><button type="button" class="btn btn--tonal btn--sm" data-consent="denied">${t('Reject')}</button><button type="button" class="btn btn--tonal btn--sm" data-consent="granted">${t('Accept')}</button></div>
</div>`;
}

/** Runs before the first paint: the theme someone picked (else the system's), and that scripts run. */
export const THEME_SCRIPT = "(()=>{const d=document.documentElement;d.classList.add('js');try{const t=localStorage.getItem('cd-theme');if(t==='light'||t==='dark')d.dataset.theme=t}catch(e){}})()";
export const THEME_SCRIPT_HASH = `sha256-${createHash('sha256').update(THEME_SCRIPT).digest('base64')}`;

export const NAV = [
  ['/how-it-works/', 'How it works'],
  ['/safety/', 'Safety'],
  ['/download/', 'Download'],
  ['/manual/', 'Manual'],
  ['/faq/', 'FAQ'],
];

const FOOT = () => [
  ['Product', [['/how-it-works/', 'How it works'], ['/safety/', 'Safety'], ['/download/', 'Download'], ['/faq/', 'FAQ']]],
  ['Help', [['/manual/', 'Manual'], [`${REPO}/issues`, 'Report a problem'], [`${REPO}/releases`, 'Releases'], [REPO, 'Source code']]],
  ['Legal', [['/legal/', 'Legal notice and trademarks'], ['/privacy/', 'Privacy'], ['/licence/', 'Licence']]],
];

/** A link inside the site, in the language being built (English-only pages keep their address). */
export const href = (path) => (path.startsWith('/') ? pathIn(language(), path) : path);

/** The slug a page's social card is named by: `/` is `home`, `/how-it-works/` is `how-it-works`. */
export const slugOf = (path) => (path === '/' ? 'home' : path.replace(/^\/|\/$/g, '').replace(/\//g, '-'));

/**
 * A whole page. `page` holds path, title, description, body, and optionally jsonld (objects),
 * cardTitle (the social card's words) and noindex.
 */
export function shell(page, { sprite }) {
  const l = language();
  const { path } = page;
  const here = pathIn(l, path);
  const url = `${SITE}${here}`;
  const translated = isTranslated(path);
  const cardLang = translated ? l.code : 'en';
  const card = `${SITE}/cards/${page.noindex ? 'home' : slugOf(path)}-${page.noindex ? 'en' : cardLang}.png`;
  const title = tr(page.title);
  const full = path === '/' || title.includes('Car Droid') ? title : `${title} | Car Droid`;
  const description = tr(page.description);
  const langs = available();
  const alternates = translated
    ? [...langs.map((x) => `<link rel="alternate" hreflang="${x.code}" href="${SITE}${pathIn(x, path)}">`), `<link rel="alternate" hreflang="x-default" href="${SITE}${path}">`].join('\n')
    : '';
  const nav = NAV.map(([p, label]) => `<a href="${href(p)}"${p === path ? ' aria-current="page"' : ''}>${t(label)}</a>`).join('');
  const langMenu = translated && langs.length > 1
    ? `<details class="langs"><summary aria-label="${t('Language')}">${icon('language')}<span>${esc(l.code.split('-')[0].toUpperCase())}</span></summary><ul>${langs.map((x) => `<li><a href="${pathIn(x, path)}" hreflang="${x.code}" lang="${x.code}" data-lang="${x.code}"${x.code === l.code ? ' aria-current="true"' : ''}>${esc(x.name)}</a></li>`).join('')}</ul></details>`
    : '';
  const themes = `<div class="theme" role="group" aria-label="${t('Theme')}">${[['system', 'auto', 'Follow the system'], ['light', 'sun', 'Light'], ['dark', 'moon', 'Dark']]
    .map(([id, ico, label]) => `<button type="button" data-theme-choice="${id}" aria-pressed="${id === 'system'}" title="${t(label)}" aria-label="${t(label)}">${icon(ico)}</button>`).join('')}</div>`;
  // The offer to switch language, in the visitor's language (site.js shows it when the browser
  // prefers another language that this page has).
  const offers = translated
    ? JSON.stringify(langs.filter((x) => x.code !== l.code).map((x) => {
      useLanguage(x);
      // In the offered language, and in its direction (an English offer on an Arabic page reads left to right).
      const o = { code: x.code, dir: x.rtl ? 'rtl' : 'ltr', href: pathIn(x, path), text: tr('This page is also in English.'), go: tr('Read it in English'), stay: tr('No, thanks') };
      return o;
    })).replace(/</g, '\\u003c')
    : '[]';
  useLanguage(l);
  const jsonld = (page.jsonld ?? []).map((o) => `<script type="application/ld+json">${JSON.stringify(o).replace(/</g, '\\u003c')}</script>`).join('\n');
  const foot = FOOT().map(([h, links]) => `<nav class="foot__col" aria-label="${t(h)}"><h2>${t(h)}</h2>${links.map(([p, label]) => `<a href="${href(p)}"${p === path ? ' aria-current="page"' : ''}>${t(label)}</a>`).join('')}</nav>`).join('');
  const footLangs = translated && langs.length > 1
    ? `<nav class="foot__langs" aria-label="${t('Language')}">${langs.map((x) => `<a href="${pathIn(x, path)}" hreflang="${x.code}" lang="${x.code}" data-lang="${x.code}"${x.code === l.code ? ' aria-current="true"' : ''}>${esc(x.name)}</a>`).join('')}</nav>`
    : '';
  const md = l.code === 'en' && !page.noindex ? `<link rel="alternate" type="text/markdown" href="${path === '/' ? '/index.md' : `${path.replace(/\/$/, '')}.md`}">` : '';

  return `<!doctype html>
<html lang="${l.code}" dir="${l.rtl ? 'rtl' : 'ltr'}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
${SITE_CONFIG.gaId ? `<meta name="cd-analytics" content="${SITE_CONFIG.gaId}">\n` : ''}<title>${esc(full)}</title>
<script>${THEME_SCRIPT}</script>
<meta name="description" content="${esc(description)}">
${page.noindex ? '<meta name="robots" content="noindex">\n' : ''}<link rel="canonical" href="${url}">
${alternates}
<meta property="og:type" content="website">
<meta property="og:site_name" content="Car Droid">
<meta property="og:locale" content="${translated ? l.og : 'en_US'}">
<meta property="og:url" content="${url}">
<meta property="og:title" content="${esc(title)}">
<meta property="og:description" content="${esc(description)}">
<meta property="og:image" content="${card}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${esc(title)}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="${esc(title)}">
<meta name="twitter:description" content="${esc(description)}">
<meta name="twitter:image" content="${card}">
<meta name="theme-color" media="(prefers-color-scheme: light)" content="#2B2F38">
<meta name="theme-color" media="(prefers-color-scheme: dark)" content="#202329">
<meta name="color-scheme" content="light dark">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="icon" href="/favicon-32.png" sizes="32x32" type="image/png">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">
<link rel="preload" href="/fonts/Unbounded-ExtraBold.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/InstrumentSans-Regular.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/site.css?v=${page.cssVersion ?? ''}">
${md}
${jsonld}
<script type="module" src="/site.js?v=${page.jsVersion ?? ''}"></script>
</head>
<body>
${sprite}
<a class="skip" href="#main">${t('Skip to content')}</a>
<header class="top">
  <div class="wrap top__in">
    <a class="logo" href="${href('/')}" aria-label="${t('Car Droid home')}">${mark()}<span>Car Droid</span></a>
    <nav class="top__nav" aria-label="${t('Site')}">${nav}</nav>
    <div class="top__tools">${langMenu}${themes}${release().files.some((f) => f.kind === 'app') ? `<a class="btn btn--primary btn--sm top__cta" href="${href('/download/')}" data-track="cta" data-cta="header-get-app">${icon('download')}${t('Get the app')}</a>` : `<a class="btn btn--primary btn--sm top__cta" href="${REPO}" data-track="cta" data-cta="header-github">${icon('github')}GitHub</a>`}</div>
    <details class="menu"><summary aria-label="${t('Menu')}">${icon('menu', 'icon menu__open')}${icon('close', 'icon menu__close')}</summary><div class="menu__panel"><nav aria-label="${t('Site')}">${nav}</nav>${themes}</div></details>
  </div>
</header>
<div class="offer" id="offer" hidden></div>
${consentBanner()}
<script type="application/json" id="cd-offers">${offers}</script>
<main id="main">
${page.body}
</main>
<footer class="foot">
  <div class="wrap">
    <div class="foot__grid">
      <div class="foot__brand"><a class="logo" href="${href('/')}">${mark()}<span>Car Droid</span></a><p>${t('Your phone’s apps on the car’s screen. Free and open source, made by an independent developer.')}</p><a class="foot__gh" href="${REPO}">${icon('github')}<span>${t('Car Droid on GitHub')}</span></a></div>
      ${foot}
    </div>
    ${footLangs}
    <p class="foot__legal">${t('Car Droid is an independent open-source project. It is not affiliated with, endorsed by or sponsored by Google, Samsung, any car maker or any streaming service. Android, Android Auto and Google Play are trademarks of Google LLC; other names are trademarks of their owners and appear here only to describe what Car Droid works with.')} <a href="/legal/">${t('Legal notice and trademarks')}</a></p>
    <p class="foot__legal">${t('The driver must never watch the screen while driving. Car Droid pauses video while the car moves, unless passenger mode is on; that mode is for passengers only.')}</p>
    ${SITE_CONFIG.gaId ? `<p class="foot__legal"><button type="button" class="foot__consent" data-consent-open>${t('Cookie settings')}</button></p>` : ''}
  </div>
</footer>
</body>
</html>
`;
}
