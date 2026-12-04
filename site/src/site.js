// SPDX-License-Identifier: GPL-3.0-or-later
// cardroid.cc's only script: the theme picker, the offer to read a page in the browser's language,
// the home page's car screen (tabs and the Simulate driving switch) and the checksum copy buttons.
// The pages work without it: the system's theme, English links, the launcher's picture.

const root = document.documentElement;
const store = {
  get: (k) => { try { return localStorage.getItem(k); } catch { return null; } },
  set: (k, v) => { try { if (v == null) localStorage.removeItem(k); else localStorage.setItem(k, v); } catch { /* private mode */ } },
};

// Theme: system (the default), light or dark.
function applyTheme(choice) {
  if (choice === 'light' || choice === 'dark') root.dataset.theme = choice;
  else delete root.dataset.theme;
  for (const b of document.querySelectorAll('[data-theme-choice]')) b.setAttribute('aria-pressed', String(b.dataset.themeChoice === (choice ?? 'system')));
}
applyTheme(store.get('cd-theme'));
for (const b of document.querySelectorAll('[data-theme-choice]')) {
  b.addEventListener('click', () => {
    const c = b.dataset.themeChoice;
    store.set('cd-theme', c === 'system' ? null : c);
    applyTheme(c === 'system' ? null : c);
  });
}

// Language: a choice made in the menus is remembered; the offer appears once, only when the
// browser prefers another language this page has and nobody chose yet.
for (const a of document.querySelectorAll('a[data-lang]')) a.addEventListener('click', () => store.set('cd-lang', a.dataset.lang));
(() => {
  if (store.get('cd-lang') || store.get('cd-offer-closed')) return;
  const offers = JSON.parse(document.getElementById('cd-offers')?.textContent ?? '[]');
  if (!offers.length) return;
  const here = root.lang.toLowerCase();
  for (const pref of navigator.languages ?? [navigator.language]) {
    const p = String(pref).toLowerCase();
    if (p === here || p.split('-')[0] === here.split('-')[0]) return; // already in a preferred language
    const o = offers.find((x) => x.code.toLowerCase() === p) ?? offers.find((x) => x.code.toLowerCase().split('-')[0] === p.split('-')[0]);
    if (!o) continue;
    const box = document.getElementById('offer');
    const inner = document.createElement('div');
    inner.className = 'wrap';
    inner.lang = o.code;
    inner.dir = o.dir ?? 'ltr';
    const text = document.createElement('span');
    text.textContent = o.text;
    const go = document.createElement('a');
    go.href = o.href;
    go.hreflang = o.code;
    go.textContent = o.go;
    go.addEventListener('click', () => store.set('cd-lang', o.code));
    const stay = document.createElement('button');
    stay.type = 'button';
    stay.textContent = o.stay;
    stay.addEventListener('click', () => { store.set('cd-offer-closed', '1'); box.hidden = true; });
    inner.append(text, go, stay);
    box.append(inner);
    box.hidden = false;
    return;
  }
})();

// The car screen.
for (const demo of document.querySelectorAll('.demo')) {
  const shots = [...demo.querySelectorAll('.demo__shot')];
  const driving = () => demo.dataset.drive === 'driving';
  const tabs = [...demo.querySelectorAll('[role="tab"]')];
  // Tabs as the WAI pattern has them: one tab in the Tab order, arrows, Home and End move.
  const show = (mode) => {
    for (const s of shots) {
      s.hidden = s.dataset.mode !== mode;
      if (!s.hidden) s.loading = 'eager';
    }
    for (const t of tabs) {
      const on = t.dataset.mode === mode;
      t.setAttribute('aria-selected', String(on));
      t.tabIndex = on ? 0 : -1;
    }
  };
  tabs.forEach((t, i) => {
    t.addEventListener('click', () => { if (!driving()) { show(t.dataset.mode); track('demo_tab', { mode: t.dataset.mode }); } });
    t.addEventListener('keydown', (e) => {
      const n = tabs.length;
      const to = { ArrowRight: (i + 1) % n, ArrowLeft: (i - 1 + n) % n, Home: 0, End: n - 1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      if (driving()) return;
      tabs[to].focus();
      show(tabs[to].dataset.mode);
    });
  });
  // While driving the paused card covers every mode, so the tabs rest until the car is parked.
  const drive = demo.querySelector('.demo__drive');
  const note = demo.querySelector('.demo__note');
  drive?.addEventListener('click', () => {
    const on = !driving();
    drive.setAttribute('aria-checked', String(on));
    demo.dataset.drive = on ? 'driving' : 'parked';
    note.textContent = on ? note.dataset.driving : note.dataset.parked;
    for (const t of tabs) if (on) t.setAttribute('aria-disabled', 'true'); else t.removeAttribute('aria-disabled');
    track('demo_drive', { driving: on ? 'on' : 'off' });
  });
}

// The recording plays by itself, muted, only where motion is welcome and only once it is in view.
const still = matchMedia('(prefers-reduced-motion: reduce)');
for (const v of document.querySelectorAll('video[data-autoplay]')) {
  if (still.matches) { v.controls = true; continue; }
  new IntersectionObserver(([e]) => { if (e.isIntersecting) v.play().catch(() => { v.controls = true; }); else v.pause(); }, { threshold: 0.4 }).observe(v);
}

// Visitor statistics (only in a build with a measurement ID, site/build/analytics.mjs): nothing is
// loaded from Google and no cookie is set before the visitor's yes. A no is asked again after six
// months, a yes after a year; Global Privacy Control counts as a no.
(() => {
  const id = document.querySelector('meta[name="cd-analytics"]')?.content;
  const banner = document.getElementById('consent');
  if (!id || !banner) return;
  const KEY = 'cd-consent';
  const DAY = 86400000;
  const saved = (() => { try { return JSON.parse(store.get(KEY) ?? 'null'); } catch { return null; } })();
  const fresh = saved && Date.now() - saved.at < (saved.v === 'granted' ? 365 : 182) * DAY;
  const gpc = navigator.globalPrivacyControl === true;
  const load = () => {
    if (window.gtag) return;
    window.dataLayer = window.dataLayer || [];
    window.gtag = function gtag() { window.dataLayer.push(arguments); };
    window.gtag('consent', 'default', { analytics_storage: 'granted', ad_storage: 'denied', ad_user_data: 'denied', ad_personalization: 'denied' });
    window.gtag('js', new Date());
    window.gtag('config', id, { allow_google_signals: false, allow_ad_personalization_signals: false, cookie_expires: 395 * 86400 });
    const s = document.createElement('script');
    s.async = true;
    s.src = `https://www.googletagmanager.com/gtag/js?id=${encodeURIComponent(id)}`;
    document.head.append(s);
  };
  // Analytics's cookies, on this host and on the site's domain.
  const forget = () => {
    const host = location.hostname;
    const domains = ['', `; domain=${host}`, `; domain=.${host.replace(/^www\./, '')}`];
    for (const c of document.cookie.split(';')) {
      const name = c.split('=')[0].trim();
      if (name.startsWith('_ga')) for (const d of domains) document.cookie = `${name}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/${d}`;
    }
  };
  const decide = (v) => {
    const was = saved?.v;
    store.set(KEY, JSON.stringify({ v, at: Date.now() }));
    banner.hidden = true;
    if (v === 'granted') load();
    else {
      forget();
      if (was === 'granted' || window.gtag) location.reload();
    }
  };
  for (const b of banner.querySelectorAll('[data-consent]')) b.addEventListener('click', () => decide(b.dataset.consent));
  for (const b of document.querySelectorAll('[data-consent-open]')) {
    b.addEventListener('click', () => { banner.hidden = false; banner.querySelector('[data-consent="granted"]')?.focus(); });
  }
  if (gpc) return;
  if (fresh && saved.v === 'granted') load();
  else if (!fresh) banner.hidden = false;
})();

// Events for Analytics, only where it was loaded after the visitor's yes (window.gtag exists then).
// An element with data-track="<event>" sends that event on click, with its other data-* values
// as parameters (downloads, as Google's file_download, carry the file's name, kind, system,
// architecture and version).
const track = (name, params) => { if (typeof window.gtag === 'function') window.gtag('event', name, params); };
document.addEventListener('click', (e) => {
  const el = e.target.closest?.('[data-track]');
  if (!el) return;
  const params = {};
  for (const [k, v] of Object.entries(el.dataset)) if (k !== 'track' && k !== 'copy') params[k] = v;
  if (el.href) params.link_url = el.href;
  track(el.dataset.track, params);
});
for (const d of document.querySelectorAll('details[data-faq]')) {
  d.addEventListener('toggle', () => { if (d.open) track('faq_open', { question: d.dataset.faq }); });
}
for (const a of document.querySelectorAll('a[data-lang]')) a.addEventListener('click', () => track('language_choice', { language: a.dataset.lang }));

// Checksums: copy on click.
for (const b of document.querySelectorAll('[data-copy]')) {
  b.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(b.dataset.copy);
      b.dataset.done = '';
      setTimeout(() => delete b.dataset.done, 1600);
    } catch { /* clipboard refused: the text stays selectable */ }
  });
}
