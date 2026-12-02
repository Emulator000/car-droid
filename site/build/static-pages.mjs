// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The pages that stay in English in every language: the manual (rendered from MANUAL.md, its one
 * source), the legal notice, privacy, the licence and the 404. The English text governs.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { esc } from './i18n.mjs';
import { REPO, SITE } from './layout.mjs';
import { mdToHtml } from './md.mjs';
import { SITE_CONFIG } from './analytics.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

function manual() {
  const md = readFileSync(join(root, 'MANUAL.md'), 'utf8').replace(/^# .*\n/, '');
  const toc = [];
  const html = mdToHtml(md, { toc });
  return {
    path: '/manual/',
    title: 'Car Droid manual',
    description: 'How to install Car Droid and use it, step by step: the app, wireless debugging, Car Droid inside Android Auto, flashing a key with Car Droid Flasher, settings, updates and troubleshooting.',
    jsonld: [{ '@context': 'https://schema.org', '@type': 'TechArticle', headline: 'Car Droid manual', url: `${SITE}/manual/`, inLanguage: 'en', about: { '@type': 'SoftwareApplication', name: 'Car Droid' } }],
    body: `
<section class="page-head">
  <div class="wrap">
    <h1>Car Droid manual</h1>
    <p class="page-head__lead">How to install Car Droid and use it, step by step. The manual is the project’s <a href="${REPO}/blob/main/MANUAL.md">MANUAL.md</a>, and is in English.</p>
  </div>
</section>
<div class="wrap doc">
  <nav class="doc__toc" aria-label="Contents"><h2>Contents</h2><ol>${toc.map(([id, text]) => `<li><a href="#${id}">${esc(text.replace(/\*\*/g, ''))}</a></li>`).join('')}</ol></nav>
  <article class="prose doc__body">${html}</article>
</div>
`,
  };
}

function legal() {
  return {
    path: '/legal/',
    title: 'Legal notice and trademarks',
    description: 'Car Droid is an independent open-source project, not affiliated with Google or any other company named on this site. Trademarks, warranty, safety terms and the key’s firmware.',
    body: `
<section class="page-head"><div class="wrap"><h1>Legal notice and trademarks</h1><p class="page-head__lead">Last updated 2 December 2026. This page is in English in every language, and the English text governs.</p></div></section>
<div class="wrap prose doc__single">
${SITE_CONFIG.publisher ? `<h2>Publisher</h2>
<p>This website is published by ${esc(SITE_CONFIG.publisher)}${SITE_CONFIG.contact ? `, reachable at <a href="mailto:${esc(SITE_CONFIG.contact)}">${esc(SITE_CONFIG.contact)}</a>` : ''}.</p>

` : ''}<h2>An independent project</h2>
<p>Car Droid is an independent open-source project. It is not affiliated with, endorsed by, sponsored by or otherwise approved by Google LLC, Samsung Electronics Co., Ltd., any car maker, any maker of wireless Android Auto adapters, or any streaming service or app named on this site.</p>

<h2>Trademarks</h2>
<p>Android, Android Auto, Google Play, Google Maps, Google Meet, Gmail, YouTube, YouTube Music, Chrome and Waze are trademarks of Google LLC. Samsung and Samsung DeX are trademarks of Samsung Electronics Co., Ltd. CarPlay is a trademark of Apple Inc. Disney+ is a trademark of Disney Enterprises, Inc. Prime Video is a trademark of Amazon.com, Inc. or its affiliates. Netflix is a trademark of Netflix, Inc. Spotify is a trademark of Spotify AB. Zoom is a trademark of Zoom Communications, Inc. Twitch is a trademark of Twitch Interactive, Inc. Hulu is a trademark of Hulu, LLC. Peacock is a trademark of NBCUniversal Media, LLC. Tubi is a trademark of Tubi, Inc. NOW is a trademark of Sky UK Limited. Raspberry Pi is a trademark of Raspberry Pi Ltd. Windows is a trademark of Microsoft Corporation; macOS is a trademark of Apple Inc.; Linux is a trademark of Linus Torvalds. Every other product and service name on this site is a trademark of its owner.</p>
<p>These names appear only to say what Car Droid works with or how it compares. Their marks appear as the icons of the services and apps Car Droid opens (from Simple Icons, which collects brand icons; a service without one gets its initial), inside screenshots of Car Droid, as the phone shows those apps’ and websites’ icons, and as GitHub’s mark beside links to the source code hosted there. Each mark belongs to its owner and is shown only to identify the product. Nothing on this site suggests that their owners make, approve or support Car Droid. “Android Auto” appears only in statements of compatibility, never in Car Droid’s name or marks.</p>

<h2>Safety</h2>
<p>Car Droid is for passengers and for when the car is parked. The driver must never watch the screen while driving, and local traffic law comes first. Car Droid follows the driving status the car reports and pauses video while the car moves; passenger mode, which keeps video playing for passengers, is off by default and turned on only by its user. The app asks for these terms to be accepted before first use. To the extent permitted by applicable law, Car Droid’s authors accept no responsibility for use while driving or in any other unsafe condition. See <a href="/safety/">Safety</a>.</p>

<h2>Streaming services and copy protection</h2>
<p>Car Droid opens streaming services through their own websites and players, with the protected playback the phone offers, under each service’s own terms and your own subscription. It never circumvents copy protection; a service that refuses playback in a phone’s browser is not offered.</p>

<h2>Wireless adapters and their firmware</h2>
<p>Car Droid Flasher changes the software of a wireless adapter that you own, at your request. Doing so may void that adapter’s warranty. Flashing removes the adapter’s CarPlay support and switches off its maker’s updater. The flasher makes and verifies a full backup of the adapter before it writes anything, and can write that backup back to the same adapter. The adapter maker’s own software is not distributed by Car Droid: the flasher builds from your adapter’s backup and the maker’s update, which it downloads from the maker. Car Droid does not modify the car, Android Auto or Google’s apps.</p>

<h2>No warranty</h2>
<p>Car Droid is free software, distributed in the hope that it will be useful, but, to the extent permitted by applicable law, without any warranty; without even the implied warranty of merchantability or fitness for a particular purpose. See the <a href="/licence/">licence</a> (GNU General Public License, version 3 or later, sections 15 and 16).</p>

<h2>Contact</h2>
<p>Questions, problems and notices: <a href="${REPO}/issues">open an issue on GitHub</a>.</p>
</div>
`,
  };
}

/** The website's first sentence when the build has Google Analytics (the paragraph goes on). */
const websiteWithAnalytics = () => '<p>cardroid.cc is a set of static pages, its fonts and pictures served by cardroid.cc itself. Nothing is loaded from another company, and no cookie is set, unless you accept visitor statistics (below).';

/** What Analytics does, on what basis, and who answers for it: only in a build with a measurement ID. */
function analyticsSections() {
  const who = esc(SITE_CONFIG.publisher);
  const mail = esc(SITE_CONFIG.privacyContact);
  return `
<h3>Visitor statistics, only if you accept</h3>
<p>With your consent, the site counts visits with Google Analytics 4, to learn which pages and languages help. Before you choose, and if you reject, nothing is loaded from Google and no cookie is set; a browser that sends Global Privacy Control counts as a no. If you accept, Google Analytics sets the cookies <code>_ga</code> and <code>_ga_${esc(SITE_CONFIG.gaId.replace(/^G-/, ''))}</code> (kept up to 13 months) and receives the pages you visit, when, the links and buttons you use on them (such as downloads), your browser, device and language, how you reached the site, and an approximate location that Google derives from your IP address (Google Analytics does not store IP addresses). Google signals and ad personalisation are off. Statistics are kept for 14 months at most.</p>
<p>The legal basis is your consent (GDPR, Article 6(1)(a)). You can withdraw it at any time with <em>Cookie settings</em> at the bottom of every page, which also deletes the cookies. Google Ireland Limited processes the data on the publisher’s behalf; Google may transfer it to the United States under the EU-US Data Privacy Framework. The site asks again after six months if you said no, after a year if you said yes.</p>

<h3>Who is responsible</h3>
<p>The controller of the data this website collects is ${who}, reachable at <a href="mailto:${mail}">${mail}</a>. You have the right to access, correct or erase your data, to restrict or object to its use, and to complain to a data protection authority, such as the one where you live.</p>
`;
}

function privacy() {
  const perms = [
    ['Camera', 'Scanning the pairing code a computer shows, when you pair with a desk setup. Optional.'],
    ['Notifications', 'Car Droid’s status, and the field where you type wireless debugging’s pairing code.'],
    ['Devices on the local network', 'Talking to a Car Droid key over its own Wi-Fi.'],
    ['Internet and network state', 'Reaching the key, Android’s debugging service on the phone itself, and the websites you open; knowing when a network comes and goes.'],
    ['Phone state (granted by the helper)', 'Only the mobile network’s type (5G, 4G) shown on the car’s rail.'],
    ['Install apps', 'Installing Car Droid again through Android’s installer so that Android Auto lists it.'],
    ['Run at startup, in the foreground, and keep the phone awake', 'Starting the helper after a restart, and keeping the car’s display running while it is shown.'],
    ['Write secure settings (granted by the helper)', 'Turning wireless debugging back on after a restart, so the helper can start.'],
    ['Android Auto’s navigation surface and car speed', 'Drawing Car Droid in Android Auto’s map area, and pausing the picture while the car moves.'],
  ];
  return {
    path: '/privacy/',
    title: 'Privacy',
    description: SITE_CONFIG.gaId
      ? 'What this website and the Car Droid app do with your data: the site counts visits with Google Analytics only if you accept; the app has no account and collects nothing about you.'
      : 'What this website and the Car Droid app do with your data: the site sets no cookies and runs no analytics; the app has no account and collects nothing about you.',
    body: `
<section class="page-head"><div class="wrap"><h1>Privacy</h1><p class="page-head__lead">Last updated 2 December 2026. In short: ${SITE_CONFIG.gaId ? 'this website counts visits with Google Analytics only if you accept' : 'this website sets no cookies and counts no visitors'}, and the app has no account and collects nothing about you.</p></div></section>
<div class="wrap prose doc__single">
<h2>This website</h2>
${SITE_CONFIG.gaId ? websiteWithAnalytics() : `<p>cardroid.cc is a set of static pages. It sets no cookies, runs no analytics and loads nothing from other companies: its fonts and pictures come from cardroid.cc itself.`} If you pick a theme or a language, that choice is kept in your own browser’s local storage and never sent anywhere. The hosting provider that serves the pages processes the technical data every web request carries, such as your IP address, to deliver them and to protect the site against abuse, under its own privacy policy. Downloads are served by GitHub under GitHub’s privacy statement.</p>
${SITE_CONFIG.gaId ? analyticsSections() : ''}

<h2>The Car Droid app</h2>
<p>The app has no account and sends no analytics, advertising or crash reports: nothing about you reaches its authors. What you set in it stays on your phone. It connects only to:</p>
<ul>
<li>Android Auto on your phone, or a Car Droid key over the key’s own Wi-Fi, to show the car’s screen;</li>
<li>Android’s own debugging service on your phone, to start its helper;</li>
<li>the websites you open on the car, including streaming services, under their own privacy policies; your logins to them stay in Chrome on your phone;</li>
<li>Google’s public website icon service, which it asks for a streaming service’s icon by the service’s web address when it has none yet. Google sees that address and your IP address, as with any web request.</li>
</ul>
<h3>Permissions and why</h3>
<div class="table-wrap"><table><thead><tr><th scope="col">Permission</th><th scope="col">What for</th></tr></thead><tbody>
${perms.map(([p, w]) => `<tr><th scope="row">${esc(p)}</th><td>${esc(w)}</td></tr>`).join('\n')}
</tbody></table></div>
<p>The rail’s calls button opens your phone dialer’s own call history on the car’s screen; Car Droid does not read your calls.</p>

<h2>Car Droid keys and the flasher</h2>
<p>A Car Droid key keeps a pairing token: only an app holding it can drive the key, and the key hands it to the Car Droid app that asks over the key’s own Wi-Fi, whose password only the phone paired with the key over Bluetooth knows. The maker’s Bluetooth and Wi-Fi pairing stays as before. Car Droid Flasher keeps backups of your key on your own computer; a backup holds the key’s Bluetooth link keys and identifiers, so do not share it.</p>

<h2>Questions</h2>
<p><a href="${REPO}/issues">Open an issue on GitHub</a>. Please do not post personal data there.</p>
</div>
`,
  };
}

function licence() {
  return {
    path: '/licence/',
    title: 'Licence',
    description: 'Car Droid is free software under the GNU General Public License, version 3 or later. The licences of the parts it includes, and of this website’s fonts and icons.',
    body: `
<section class="page-head"><div class="wrap"><h1>Licence</h1><p class="page-head__lead">Car Droid is free software: you can redistribute it and change it under the terms of the GNU General Public License, version 3 or (at your option) any later version.</p></div></section>
<div class="wrap prose doc__single">
<p>The full text is in the repository’s <a href="${REPO}/blob/main/LICENSE">LICENSE</a> file and at <a href="https://www.gnu.org/licenses/gpl-3.0.html">gnu.org</a>. Every release is built from the public source code; the source of each release is its tag on GitHub.</p>
<h2>Parts with their own licences</h2>
<div class="table-wrap"><table><thead><tr><th scope="col">Part</th><th scope="col">Licence</th></tr></thead><tbody>
<tr><th scope="row">Android Auto message definitions, from aasdk</th><td>GPL 3.0 or later</td></tr>
<tr><th scope="row">libadb-android (the app’s wireless debugging client)</th><td>GPL 3.0 or later, or Apache 2.0</td></tr>
<tr><th scope="row">spake2-java, used by libadb-android for pairing</th><td>LGPL 3.0</td></tr>
<tr><th scope="row">Display and input calls following scrcpy</th><td>Apache 2.0</td></tr>
<tr><th scope="row">AndroidX, Jetpack Compose, Conscrypt, ZXing Android Embedded</th><td>Apache 2.0</td></tr>
<tr><th scope="row">Bouncy Castle</th><td>MIT</td></tr>
<tr><th scope="row">xfel, bundled with Car Droid Flasher</th><td>MIT</td></tr>
<tr><th scope="row">libusb, inside xfel</th><td>LGPL 2.1 or later</td></tr>
<tr><th scope="row">SDL 3, in the car emulator</th><td>zlib</td></tr>
<tr><th scope="row">OpenSSL</th><td>Apache 2.0</td></tr>
<tr><th scope="row">OpenH264, which encodes the key’s own screens</th><td>BSD 2-Clause</td></tr>
<tr><th scope="row">Google Sans, the font of a Car Droid key’s pictures</th><td>SIL Open Font License 1.1</td></tr>
<tr><th scope="row">Unbounded and Instrument Sans fonts</th><td>SIL Open Font License 1.1</td></tr>
<tr><th scope="row">This website’s icons: Material Icons; the GitHub mark and the services’ and apps’ marks from Simple Icons (the marks belong to their owners)</th><td>Apache 2.0; CC0 1.0</td></tr>
</tbody></table></div>
<p>The desktop bundles carry the licences of the parts they contain in a <code>licences</code> folder; for the app, this page and the repository name each part and its source.</p>
</div>
`,
  };
}

function notFound() {
  return {
    path: '/404.html',
    title: 'Page not found',
    description: 'This address has no page on cardroid.cc.',
    noindex: true,
    body: `
<section class="page-head"><div class="wrap"><h1>This page is not here</h1><p class="page-head__lead">The address may be old or mistyped. The <a href="/">home page</a>, the <a href="/manual/">manual</a> and the <a href="/download/">downloads</a> are good places to start.</p></div></section>
`,
  };
}

export const englishPages = () => [manual(), legal(), privacy(), licence(), notFound()];
