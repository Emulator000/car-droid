// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The translated pages of cardroid.cc, written in English. Every sentence goes through `t` or `th`
 * (i18n.mjs); names of products, commands and hashes go through `esc`. Copy rules (check.mjs holds
 * the first two): no em dashes and no exclamation marks in shipped copy, only claims of what ships,
 * "Android Auto" only as a compatibility statement, never in a name or a headline of ours.
 */
import { esc, t, th, tr, language } from './i18n.mjs';
import { REPO, SITE, href, icon, mark } from './layout.mjs';
import { release } from './release.mjs';
import { carDemo } from './demo.mjs';
import { brandMark, serviceMark } from './brands.mjs';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** A screenshot from site/public/media (WebP), at its natural size, lazy unless `eager`. */
export function shot(name, alt, { w = 1280, h = 720, cls = '', eager = false } = {}) {
  return `<img class="shot ${cls}" src="/media/${name}.webp" width="${w}" height="${h}" alt="${t(alt)}"${eager ? ' fetchpriority="high"' : ' loading="lazy"'} decoding="async">`;
}

/** A phone capture (540 by 1110) in a phone's outline; with `dark`, the dark capture shows in the dark theme. */
function phone(name, alt, { dark = null } = {}) {
  const img = (n, cls) => `<img class="phone__shot ${cls}" src="/media/${n}.webp" width="540" height="1110" alt="${t(alt)}" loading="lazy" decoding="async">`;
  return `<div class="phone">${dark ? img(name, 'only-light') + img(dark, 'only-dark') : img(name, '')}</div>`;
}

/**
 * The Watch panel's services, from the app's own list (streaming-sites.tsv): for each language,
 * the big worldwide ones, then its country's, then more worldwide ones, as the app orders them
 * for a phone there. Services that refuse a phone's browser are not listed.
 */
const SITES_TSV = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'apps', 'companion', 'core', 'src', 'main', 'resources', 'streaming-sites.tsv');
const COUNTRIES = { en: ['US', 'GB'], it: ['IT'], es: ['ES'], 'pt-BR': ['BR'], fr: ['FR'], de: ['DE'], 'zh-CN': ['CN'], ja: ['JP'], ar: ['SA', 'AE', 'EG'] };
const SERVICES = readFileSync(SITES_TSV, 'utf8').split('\n')
  .filter((l) => l.trim() && !l.startsWith('#'))
  .map((l) => l.split('\t'))
  .filter(([, , status]) => status !== 'REFUSED' && status !== 'APP_ONLY')
  .map(([name, , , , countries]) => ({ name, countries: countries.split(',') }));
const WATCH_TILES = 16;
const HEADLINERS = 4;

function streamingFor(code) {
  const here = COUNTRIES[code] ?? [];
  const everywhere = SERVICES.filter((s) => s.countries.includes('*'));
  // A country's own services before those of many countries.
  const local = SERVICES.filter((s) => s.countries.some((c) => here.includes(c))).sort((a, b) => a.countries.length - b.countries.length);
  const names = [...new Set([...everywhere.slice(0, HEADLINERS), ...local, ...everywhere.slice(HEADLINERS)].map((s) => s.name))];
  return names.slice(0, WATCH_TILES);
}

/** An apps row's icon, one size for every row so their text lines up: the first app's mark, or a category icon. */
function appIcon(ico, mark) {
  return mark ? `<span class="app-icon">${brandMark(mark)}</span>` : `<span class="app-icon app-icon--plain">${icon(ico)}</span>`;
}

/** [icon, names, what, names are words to translate, the first app's mark (else the icon)] */
const APPS = [
  ['navigation', 'Google Maps, Waze', 'Navigation, beside anything else', false, 'googlemaps'],
  ['call', 'Google Meet, Zoom', 'Video calls while parked', false, 'googlemeet'],
  ['desktop', 'Samsung DeX', 'Your phone’s desktop on the car’s screen', false, null],
  ['play', 'Spotify, podcasts, audiobooks', 'The player you already use, with its own screens', true, 'spotify'],
  ['external', 'Chrome', 'The whole web, at the car’s size', false, 'googlechrome'],
  ['car', 'EV charging, parking, tolls', 'The apps Android Auto does not list', true, null],
];

// ---------------------------------------------------------------------------------------------
// Home

function home() {
  const apk = release().files.some((f) => f.kind === 'app');
  const cta = apk
    ? `<a class="btn btn--primary" href="${href('/download/')}" data-track="cta" data-cta="hero-download">${icon('download')}${t('Download for Android')}</a>`
    : `<a class="btn btn--primary" href="${REPO}/releases" data-track="cta" data-cta="hero-releases">${icon('github')}${t('Follow the releases')}</a>`;
  const faqs = FAQ.slice(0, 4);
  return {
    path: '/',
    title: 'Car Droid: your phone’s apps on the car’s screen',
    cardTitle: 'Your phone’s apps on the car’s screen',
    description: 'Any Android app, the web and your streaming services on your car’s screen, with touch. Works with Android Auto over USB or wireless, without root. Free.',
    jsonld: [softwareLd(), sourceLd(), websiteLd(), faqLd(faqs)],
    body: `
<section class="hero" aria-labelledby="hero-title">
  <div class="hero__shapes" aria-hidden="true"><i class="hero__drop"></i><i class="hero__disc"></i></div>
  <div class="wrap">
    <div class="hero__text">
      <h1 id="hero-title">${t('Your phone’s apps, on the car’s screen.')}</h1>
      <p class="hero__lead">${t('Car Droid is a launcher made for the car. Open any app on your phone, the web or the streaming services you pay for, and use them with the car’s touchscreen: inside Android Auto, over a cable or wireless, with nothing but the app. A Car Droid key gives it the whole screen.')}</p>
      <div class="hero__ctas">
        ${cta}
        <a class="btn btn--ghost" href="${href('/how-it-works/')}" data-track="cta" data-cta="hero-how-it-works">${t('See how it works')}</a>
      </div>
    </div>
    ${carDemo()}
    <ul class="hero__facts">
      <li>${icon('check')}${t('Works with Android Auto, over USB or wireless')}</li>
      <li>${icon('check')}${t('Android 11 or newer, no root')}</li>
      <li>${icon('check')}${t('Video for passengers, paused while the car moves')}</li>
      <li>${icon('check')}${t('Free and open source')}</li>
    </ul>
  </div>
</section>

<section class="band" aria-labelledby="ways-title">
  <div class="wrap">
    <h2 id="ways-title">${t('Two ways to use it')}</h2>
    <p class="band__lead">${t('Start inside Android Auto with nothing but the app. Add a Car Droid key when you want the whole screen.')}</p>
    ${twoWays()}
  </div>
</section>

<section class="band band--tight" aria-labelledby="box-title">
  <div class="wrap">
    <h2 id="box-title">${t('No Android box to buy')}</h2>
    <p class="band__lead">${t('Android boxes for the car put a second, separate Android between you and the car. Car Droid uses the one you already carry.')}</p>
    <div class="points">
      <div><h3>${t('Your phone’s power')}</h3><p>${t('Apps run on your phone’s processor and graphics, which in a recent phone are usually far stronger than the budget chips most car boxes use.')}</p></div>
      <div><h3>${t('Your apps and accounts')}</h3><p>${t('Everything you installed and signed in to, as it is: nothing to install or sign in to a second time.')}</p></div>
      <div><h3>${t('One device to keep up to date')}</h3><p>${t('No second device with its own updates, and no second data plan or hotspot: apps use your phone’s connection.')}</p></div>
    </div>
  </div>
</section>

<section class="band band--tight" aria-labelledby="launcher-title">
  <div class="wrap">
    <h2 id="launcher-title">${t('A launcher made for the car')}</h2>
    <p class="band__lead">${t('Big targets, a rail on the driver’s side and room for two apps at once, laid out the way your car already lays out Android Auto.')}</p>
    <div class="rows">
      <article class="row">
        <div class="row__text">
          <h3>${t('Every app you already have')}</h3>
          <p>${t('Apps run on a display of their own, sized for the car, so the phone’s screen can stay dark in your pocket. Search for an app, open it, and switch between the ones you opened from the rail.')}</p>
        </div>
        <figure class="row__fig">${shot('car-launcher', 'Car Droid’s launcher on a 1280 by 720 car screen: the rail on the left, the Watch panel and the phone’s apps as tiles')}</figure>
      </article>
      <article class="row">
        <div class="row__text">
          <h3>${t('Split screen and floating windows')}</h3>
          <p>${t('Keep navigation on the driver’s side and open music, a call or a website beside it, or float it on top. Android Auto’s own map can sit in the launcher too, at its real size.')}</p>
        </div>
        <figure class="row__fig"><video class="shot" src="/media/car-tour.mp4" poster="/media/demo-split.webp" width="1280" height="720" muted loop playsinline preload="none" data-autoplay aria-label="${t('A recording of Car Droid on a car screen: a map opens, a music app joins it in split screen, the map floats over it and docks again')}"></video></figure>
      </article>
      <article class="row">
        <div class="row__text">
          <h3>${t('The rail where your car expects it')}</h3>
          <p>${t('On wide screens the rail stands on the driver’s side. On 800 by 480 screens it runs along the bottom, where Android Auto keeps its own bar. Home, back, your open apps, split screen, recent calls and the phone’s settings are one tap away.')}</p>
        </div>
        <figure class="row__fig">${shot('car-compact', 'Car Droid on a compact 800 by 480 car screen with the rail along the bottom', { w: 800, h: 480 })}</figure>
      </article>
    </div>
  </div>
</section>

<section class="band" aria-labelledby="apps-title">
  <div class="wrap apps">
    <div class="apps__text">
      <h2 id="apps-title">${t('Not only apps made for cars')}</h2>
      <p class="band__lead">${t('Android Auto lists a short set of apps made for it. Car Droid opens the rest of your phone: anything with a launcher icon runs on the car’s screen, with touch.')}</p>
      <p class="fine">${t('Some apps protect their video and show it black on any screen that is not the phone’s own. Their websites in the Watch panel often play instead.')}</p>
    </div>
    <ul class="apps__list">
      ${APPS.map(([ico, names, what, words, mark]) => `<li>${appIcon(ico, mark)}<div><strong>${words ? t(names) : esc(names)}</strong><span>${t(what)}</span></div></li>`).join('')}
    </ul>
  </div>
</section>

<section class="band band--soft" aria-labelledby="watch-title">
  <div class="watch__disc" aria-hidden="true"></div>
  <div class="wrap watch">
    <div class="watch__text">
      <p class="badge">${t('For passengers only')}</p>
      <h2 id="watch-title">${t('Films and series for the passengers')}</h2>
      <p class="band__lead">${t('The Watch panel opens the streaming services’ own websites in Chrome’s engine, with the phone’s protected playback and your Chrome logins. The panel and its badge say who it is for: the passengers.')}</p>
      <p class="fine">${t('The panel lists services by your country and the apps on your phone. Whether one plays depends on its own rules: NOW plays in tests, and Netflix does not allow playback in a phone’s browser, so Car Droid does not offer it.')}</p>
    </div>
    <ul class="services" aria-label="${t('Websites in the Watch panel')}">
      ${streamingFor(language().code).map((name) => `<li>${serviceMark(name)}${esc(name)}</li>`).join('')}
      <li class="services__more">${t('and more, by country')}</li>
    </ul>
  </div>
</section>

<section class="band band--ink" aria-labelledby="safety-title">
  <div class="wrap safety">
    <h2 id="safety-title">${t('The car decides when video plays')}</h2>
    <div class="safety__grid">
      <div><h3>${t('Video pauses while the car moves')}</h3><p>${t('Inside Android Auto, Car Droid’s picture pauses while the car moves and the sound keeps playing; an unknown speed counts as moving. With a key, the screen goes back to Android Auto until the car stops.')}</p></div>
      <div><h3>${t('Passenger mode is off')}</h3><p>${t('Video while moving is a separate setting for passengers, off by default, and Car Droid never turns it on by itself. In the app it is a question of its own, changed in Settings; on a key, a line in its settings file.')}</p></div>
      <div><h3>${t('The real driving status, always')}</h3><p>${t('Android Auto always receives the car’s real driving status. Car Droid never hides it or changes it.')}</p></div>
    </div>
    <a class="btn btn--tonal" href="${href('/safety/')}">${t('Read about safety')}</a>
  </div>
</section>

<section class="band" aria-labelledby="setup-title">
  <div class="wrap">
    <h2 id="setup-title">${t('Set up once, on the phone')}</h2>
    <p class="band__lead">${t('A guide in the app shows one step at a time: the safety terms, a few permissions, developer options and a pairing you do once at home. After that, Car Droid starts by itself in the car.')}</p>
    <div class="phones">
      <figure>${phone('phone-setup', 'The setup guide in the Car Droid app, with the step that turns on developer options', { dark: 'phone-setup-dark' })}<figcaption>${t('One step at a time, each with its own button.')}</figcaption></figure>
      <figure>${phone('phone-ready', 'Car Droid’s home screen: Ready for the car, with the setup guide below it', { dark: 'phone-ready-dark' })}<figcaption>${t('Once ready, it waits for the car.')}</figcaption></figure>
      <figure>${phone('phone-settings', 'Car Droid’s settings: performance mode, sound and picture timing, passenger use not allowed, and where Car Droid opens')}<figcaption>${t('Settings, where passenger use stays off until you change it.')}</figcaption></figure>
    </div>
    <p><a class="link" href="${href('/safety/')}">${t('See the safety terms and the passenger question')}</a></p>
  </div>
</section>

<section class="band band--tight" aria-labelledby="key-title">
  <div class="wrap key">
    <div class="key__text">
      <h2 id="key-title">${t('Full screen with a Car Droid key')}</h2>
      <p class="band__lead">${t('A Car Droid key is a supported wireless Android Auto adapter, flashed once from your computer with Car Droid Flasher. The car still sees Android Auto, passed on exactly as the original adapter did, and Car Droid takes the whole screen when you ask for it.')}</p>
      <ol class="steps">
        <li><strong>${t('Back up')}</strong><span>${t('The flasher saves a full, verified copy of the key before anything else.')}</span></li>
        <li><strong>${t('Build')}</strong><span>${t('It builds Car Droid from that backup and the maker’s own latest update.')}</span></li>
        <li><strong>${t('Flash')}</strong><span>${t('It writes only what changes and reads every write back. The key’s backup can be written back at any time.')}</span></li>
      </ol>
      <p class="fine">${t('Supported today: the smartBox wireless adapter. Flashing removes CarPlay from it. Keys are recognised by how they behave, so adding one is a profile, not a new program.')}</p>
    </div>
    <figure class="key__fig">${shot('flasher', 'Car Droid Flasher on a computer, at the step that puts the key in recovery mode', { w: 980, h: 680 })}<figcaption>${t('Car Droid Flasher for Windows, macOS and Linux.')}</figcaption></figure>
  </div>
</section>

<section class="band band--tight" aria-labelledby="open-title">
  <div class="wrap"><div class="open">
    <div>
      <h2 id="open-title">${t('Open source, and yours to check')}</h2>
      <p class="band__lead">${t('Car Droid is free software under the GNU GPL 3.0 or later. The code, every release and its checksums are on GitHub. The app needs no account and sends no analytics: nothing about you reaches its authors.')}</p>
    </div>
    <div class="open__ctas">
      <a class="btn btn--primary" href="${href('/download/')}" data-track="cta" data-cta="open-download">${icon('download')}${t('Download')}</a>
      <a class="btn btn--ghost" href="${REPO}" data-track="cta" data-cta="open-source-code">${icon('github')}${t('Source code')}</a>
    </div>
  </div></div>
</section>

<section class="band" aria-labelledby="faq-title">
  <div class="wrap"><div class="faq">
    <h2 id="faq-title">${t('Questions')}</h2>
    ${faqList(faqs)}
    <p><a class="link" href="${href('/faq/')}">${t('All questions')}</a></p>
  </div></div>
</section>
`,
  };
}

function twoWays() {
  return `<div class="ways">
      <article class="way way--ink">
        <h3>${t('Inside Android Auto')}</h3>
        <p>${t('Nothing to flash. Car Droid opens among Android Auto’s apps, in its map area, on any car with Android Auto: a cable, built-in wireless or a wireless adapter.')}</p>
        <div class="route" aria-hidden="true"><span>${icon('phone')}</span><i></i><span>${icon('car')}</span></div>
        <ul class="ticks">
          <li>${t('Only the phone app')}</li>
          <li>${t('Android Auto’s bar stays around it')}</li>
          <li>${t('Any car with Android Auto')}</li>
        </ul>
      </article>
      <article class="way way--soft">
        <h3>${t('Full screen, with a Car Droid key')}</h3>
        <p>${t('Flash a supported wireless adapter once and Car Droid can take the car’s whole screen. Android Auto stays one tap away, and the key passes it to the car as the original did.')}</p>
        <div class="route" aria-hidden="true"><span>${icon('phone')}</span><i></i><span>${icon('key')}</span><i></i><span>${icon('car')}</span></div>
        <ul class="ticks">
          <li>${t('The car’s whole screen')}</li>
          <li>${t('Android Auto one tap away')}</li>
          <li>${t('Backup first, restore any time')}</li>
        </ul>
      </article>
    </div>`;
}

// ---------------------------------------------------------------------------------------------
// How it works

function howItWorks() {
  return {
    path: '/how-it-works/',
    title: 'How Car Droid works',
    description: 'How Car Droid puts your phone’s apps on the car’s screen: inside Android Auto with only the app, or full screen with a flashed wireless adapter.',
    jsonld: [breadcrumbLd('How it works', '/how-it-works/')],
    body: `
<section class="page-head">
  <div class="wrap">
    <h1>${t('How Car Droid works')}</h1>
    <p class="page-head__lead">${t('Car Droid needs what you may already own: an Android phone and a car with Android Auto. For the whole screen, add a supported wireless Android Auto adapter. The app does the rest.')}</p>
  </div>
</section>

<section class="band band--tight">
  <div class="wrap">
    ${twoWays()}
  </div>
</section>

<section class="band band--tight" aria-labelledby="inside-title">
  <div class="wrap prose">
    <h2 id="inside-title">${t('With only the app')}</h2>
    <p>${t('Android Auto lets navigation apps draw their own map. Car Droid is one of them: in the area where a map would be, it draws its launcher, and Android Auto encodes it and sends it to the car like any map. The car’s touches come back to Car Droid the same way.')}</p>
    <p>${t('Android Auto lists only apps it believes came from Google Play. Car Droid is installed from its website, so the app installs itself again once through Android’s own installer, naming Google Play as the source. You tap Update once; Android Auto’s developer settings are not needed.')}</p>
    <p>${t('Because Car Droid is inside Android Auto, it follows the speed Android Auto reports: while the car moves it pauses its whole picture, unless you said yes to passenger use.')}</p>
  </div>
</section>

<section class="band band--tight" aria-labelledby="key-way-title">
  <div class="wrap prose">
    <h2 id="key-way-title">${t('Full screen with a Car Droid key')}</h2>
    <p>${t('To the car, a Car Droid key is a phone on a cable. To the phone, it is a wireless car. The key relays the phone’s Android Auto session to the car message for message, as the original adapter does, and adds nothing of its own toward the car.')}</p>
    <p>${t('When you tap Show on the car, the key replaces only the pictures in Android Auto’s video with the ones Car Droid sends from the phone: H.264 from the phone’s hardware encoder, at the car’s size and frame rate. The sound stays Android Auto’s own. Holding the screen’s corner or the car’s Home key goes back to Android Auto, and so does the car starting to move, unless passenger mode is on.')}</p>
    <p>${t('Flashing changes only the adapter. Its software stays the maker’s own, plus Car Droid’s agent, with three changes: CarPlay is removed to make room, so a Car Droid key works with Android Auto only; the maker’s update page and updater are switched off, so updates come through Car Droid Flasher; and the key shows Car Droid’s look. The backup the flasher made of that key puts its original software back at any time.')}</p>
  </div>
</section>

<section class="band band--tight" aria-labelledby="helper-title">
  <div class="wrap prose">
    <h2 id="helper-title">${t('The helper on the phone')}</h2>
    <p>${t('To create a display for the car and pass the car’s touches to the apps on it, Car Droid starts a small helper with the rights of Android’s debugging shell, the same rights a computer has over adb. No root is involved.')}</p>
    <p>${t('Car Droid starts it through Android’s own wireless debugging, which you pair once at home on your Wi-Fi. It then also turns on adb’s TCP port, 5555, and reaches it at 127.0.0.1 on the phone itself, so the helper comes back by itself in the car, without any network, when plugging in the phone restarts Android’s debugging service.')}</p>
    <div class="note"><h3>${icon('shield')}${t('What this means for security')}</h3><p>${t('While port 5555 is on, computers you have already allowed for debugging can also reach it over the network you are on; any other device makes the phone ask you first. A restart turns the port off until Car Droid turns it on again through wireless debugging. You can switch developer options off at any time; Car Droid then cannot start its helper until you turn them on and pair again.')}</p></div>
  </div>
</section>

<section class="band band--tight" aria-labelledby="needs-title">
  <div class="wrap">
    <h2 id="needs-title">${t('What you need')}</h2>
    <div class="table-wrap"><table class="spec">
      <thead><tr><th scope="col"></th><th scope="col">${t('Inside Android Auto')}</th><th scope="col">${t('With a Car Droid key')}</th></tr></thead>
      <tbody>
        <tr><th scope="row">${t('Phone')}</th><td>${t('Android 11 or newer')}</td><td>${t('Android 11 or newer')}</td></tr>
        <tr><th scope="row">${t('Car')}</th><td>${t('Android Auto with a touchscreen, by cable or wireless')}</td><td>${t('Android Auto with a touchscreen and a USB port')}</td></tr>
        <tr><th scope="row">${t('Hardware')}</th><td>${t('None')}</td><td>${t('A supported wireless adapter (today the smartBox)')}</td></tr>
        <tr><th scope="row">${t('Computer')}</th><td>${t('None')}</td><td>${t('Once, to flash the key: Windows, macOS or Linux')}</td></tr>
        <tr><th scope="row">${t('Screen')}</th><td>${t('Android Auto’s map area')}</td><td>${t('The whole screen')}</td></tr>
      </tbody>
    </table></div>
  </div>
</section>

<section class="band band--tight" aria-labelledby="compare-title">
  <div class="wrap">
    <h2 id="compare-title">${t('How it compares')}</h2>
    <p class="band__lead">${t('There are other ways to get more than Android Auto on a car’s screen. This is how they usually differ.')}</p>
    <div class="table-wrap"><table class="spec spec--compare">
      <thead><tr><th scope="col"></th><th scope="col">Car Droid</th><th scope="col">${t('Phone mirroring apps')}</th><th scope="col">${t('Android boxes for the car')}</th></tr></thead>
      <tbody>
        <tr><th scope="row">${t('Your phone’s own apps and accounts')}</th><td class="yes">${t('Yes')}</td><td class="yes">${t('Yes')}</td><td>${t('No, a second Android with its own apps')}</td></tr>
        <tr><th scope="row">${t('Laid out for the car')}</th><td class="yes">${t('Launcher, split screen, floating window')}</td><td>${t('Usually the phone’s screen, scaled')}</td><td class="yes">${t('Their own launcher')}</td></tr>
        <tr><th scope="row">${t('Phone screen stays off')}</th><td class="yes">${t('Yes, apps run on a display of their own')}</td><td>${t('Usually not')}</td><td class="yes">${t('Yes')}</td></tr>
        <tr><th scope="row">${t('Runs on')}</th><td class="yes">${t('Your phone’s processor')}</td><td>${t('Your phone’s processor')}</td><td>${t('The box’s own, usually a budget chip')}</td></tr>
        <tr><th scope="row">${t('Without extra hardware')}</th><td class="yes">${t('Yes, inside Android Auto')}</td><td class="yes">${t('Yes')}</td><td>${t('No')}</td></tr>
        <tr><th scope="row">${t('Follows the car’s driving status')}</th><td class="yes">${t('Yes, passenger mode off by default')}</td><td>${t('Varies')}</td><td>${t('Varies')}</td></tr>
        <tr><th scope="row">${t('Root')}</th><td class="yes">${t('Not needed')}</td><td>${t('Some need it')}</td><td>${t('Not applicable')}</td></tr>
        <tr><th scope="row">${t('Source code')}</th><td class="yes">${t('Open, GPL 3.0')}</td><td>${t('Usually closed')}</td><td>${t('Closed')}</td></tr>
      </tbody>
    </table></div>
  </div>
</section>

<section class="band band--tight" aria-labelledby="keys-title">
  <div class="wrap">
    <h2 id="keys-title">${t('Supported keys')}</h2>
    <div class="table-wrap"><table class="spec">
      <thead><tr><th scope="col">${t('Key')}</th><th scope="col">${t('Status')}</th></tr></thead>
      <tbody>
        <tr><th scope="row">${t('smartBox wireless adapter (Allwinner V851S, 16 MiB flash)')}</th><td class="yes">${t('Supported')}</td></tr>
        <tr><th scope="row">${t('Raspberry Pi (Zero 2 W, 4, 5)')}</th><td>${t('Planned, do it yourself: it needs Android Auto certificates of your own')}</td></tr>
        <tr><th scope="row">${t('A phone on a USB cable, with the desk car emulator')}</th><td class="yes">${t('Works, for testing')}</td></tr>
      </tbody>
    </table></div>
    <p class="fine">${th('Keys are recognised by how they behave, never by a list of USB ids, and everything specific to a model lives in its profile. Have another adapter? <a href="{repo}/issues">Open an issue</a> with its name.', { repo: REPO })}</p>
  </div>
</section>
`,
  };
}

// ---------------------------------------------------------------------------------------------
// Safety

function safety() {
  return {
    path: '/safety/',
    title: 'Safety: video is for passengers',
    description: 'Car Droid follows your car’s driving status and pauses video while the car moves. Passenger mode is off by default and never turns on by itself.',
    jsonld: [breadcrumbLd('Safety', '/safety/')],
    body: `
<section class="page-head page-head--ink">
  <div class="wrap">
    <h1>${t('Video is for passengers')}</h1>
    <p class="page-head__lead">${t('The driver must never watch the screen while driving. Car Droid is built around that: it follows the car, it says who video is for, and it never decides on your behalf to keep playing.')}</p>
  </div>
</section>

<section class="band band--tight">
  <div class="wrap prose">
    <h2>${t('What Car Droid does while the car moves')}</h2>
    <ul class="ticks ticks--big">
      <li><strong>${t('With a Car Droid key:')}</strong> ${t('Car Droid follows the driving status the car reports, or the car’s speed when the car never reports being parked. When the car starts moving, Car Droid gives the screen back to Android Auto.')}</li>
      <li><strong>${t('Inside Android Auto:')}</strong> ${t('Car Droid follows the speed Android Auto reports. While the car moves, it pauses its whole picture and shows “Paused while the car moves”; the sound keeps playing. When the speed is unknown, it counts as moving.')}</li>
      <li><strong>${t('Always:')}</strong> ${t('Android Auto receives the car’s real driving status. Car Droid never hides it, delays it or changes it, so Android Auto’s own limits keep working.')}</li>
    </ul>
    <figure class="row__fig">${shot('demo-paused', 'Car Droid on the car while it moves: the picture paused, with the message Paused while the car moves')}<figcaption class="fine">${t('What the car shows while it moves, inside Android Auto.')}</figcaption></figure>
  </div>
</section>

<section class="band band--tight">
  <div class="wrap split">
  <div class="prose">
    <h2>${t('Passenger mode')}</h2>
    <p>${t('Passenger mode keeps the picture playing while the car moves, for passengers, while the driver keeps their eyes on the road. It is off by default, and these rules hold:')}</p>
    <ul class="ticks">
      <li>${t('It is off in every default.')}</li>
      <li>${t('Inside Android Auto it is a question of its own, asked once after the safety terms, never folded into them.')}</li>
      <li>${t('Car Droid never turns it on by itself, and you can turn it off in Settings at any time.')}</li>
      <li>${t('With a key it is a line in the key’s settings file, off unless you change it before flashing.')}</li>
    </ul>
    <p>${t('Use it only where the law allows a screen showing video in view of passengers, and where the driver cannot see it. Local traffic law comes first.')}</p>
  </div>
  <div class="phones phones--two">
    <figure>${phone('phone-terms', 'The safety terms in the Car Droid app: for passengers only, drive safe', { dark: null })}<figcaption>${t('The safety terms, before first use.')}</figcaption></figure>
    <figure>${phone('phone-passenger', 'The question about passengers watching while the car moves, with Allow for passengers and Not now', { dark: null })}<figcaption>${t('The passenger question, asked on its own.')}</figcaption></figure>
  </div>
  </div>
</section>

<section class="band band--tight">
  <div class="wrap prose">
    <h2>${t('Marked for passengers')}</h2>
    <p>${t('The streaming services sit in the Watch panel, with its badge “For passengers only”, so they are never confused with what the driver needs. Navigation, calls and music stay where the driver expects them.')}</p>
    <h2>${t('The terms you accept')}</h2>
    <p>${t('Before first use the app shows its safety terms and asks you to accept them. They say what this page says: the driver must never watch the screen while driving, passengers only, local law first. Car Droid’s authors accept no responsibility for use while driving or in any other unsafe condition.')}</p>
  </div>
</section>
`,
  };
}

// ---------------------------------------------------------------------------------------------
// Download

const OS_NAMES = { android: 'Android', windows: 'Windows', macos: 'macOS', linux: 'Linux' };
const ARCH_NAMES = { x86_64: 'x86-64', arm64: 'Apple silicon (arm64)', universal: '' };

function fmtSize(n) {
  return n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} kB`;
}

function fileRow(f, rel) {
  const url = f.url ?? `${REPO}/releases/download/${encodeURIComponent(rel.tag ?? rel.version)}/${encodeURIComponent(f.name)}`;
  const arch = f.os === 'macos' ? (f.arch === 'arm64' ? 'Apple silicon' : 'Intel') : ARCH_NAMES[f.arch] ?? f.arch;
  return `<li class="file">
    <div class="file__main"><a class="file__name" href="${url}" data-track="file_download" data-file_name="${esc(f.name)}" data-file_kind="${esc(f.kind)}" data-file_os="${esc(f.os)}" data-file_arch="${esc(f.arch)}" data-file_version="${esc(rel.version)}">${icon('download')}<span>${esc(OS_NAMES[f.os] ?? f.os)}${arch ? ` <small>${esc(arch)}</small>` : ''}</span></a><span class="file__meta">${esc(f.name)}, ${esc(fmtSize(f.size))}</span></div>
    <div class="hash"><span class="hash__label">SHA-256</span><code>${esc(f.sha256)}</code><button type="button" class="hash__copy" data-track="copy_checksum" data-file_name="${esc(f.name)}" data-copy="${esc(f.sha256)}" aria-label="${t('Copy the SHA-256 checksum')}">${icon('copy')}</button></div>
  </li>`;
}

function download() {
  const rel = release();
  const has = (kind) => rel.files.filter((f) => f.kind === kind);
  const none = rel.version ? '' : `<p class="soon soon--page">${th('The first public release is being prepared. <a href="{repo}/releases">Watch the releases on GitHub</a> to hear when it lands, or <a href="{repo}#building">build it from the source code</a> today.', { repo: REPO })}</p>`;
  const group = (kind, title, text, extra = '') => {
    const files = has(kind);
    return `<section class="dl" aria-labelledby="dl-${kind}">
      <div class="dl__head"><h2 id="dl-${kind}">${t(title)}</h2><p>${t(text)}</p>${extra}</div>
      ${files.length ? `<ul class="files">${files.map((f) => fileRow(f, rel)).join('')}</ul>` : rel.version ? `<p class="soon">${th('Not part of this release. <a href="{repo}/releases">All releases</a>', { repo: REPO })}</p>` : ''}
    </section>`;
  };
  // The version and the ISO date isolated left to right: in an Arabic sentence the date's parts
  // would otherwise be laid out right to left (2026-12-04 shown as 04-12-2026).
  const ltr = (v) => `<bdi dir="ltr">${esc(v)}</bdi>`;
  const version = rel.version ? `<p class="page-head__meta">${th('Version {v}, released {date}.', { v: ltr(rel.version), date: ltr(rel.date) })}</p>` : '';
  const cert = rel.apkCertSha256 ? `<p class="fine">${t('The APK is signed with the certificate whose SHA-256 fingerprint is:')} <code class="wrapcode">${esc(rel.apkCertSha256)}</code></p>` : '';
  // Obtainium (an app that installs updates from GitHub releases) through its redirect page, as its
  // documentation suggests: it opens Obtainium with Car Droid filled in, or offers to install it.
  const obtainiumApp = { id: 'app.cardroid', url: REPO, author: 'Emulator000', name: 'Car Droid' };
  const obtainium = rel.files.some((f) => f.kind === 'app')
    ? `<div class="obtainium"><a class="btn btn--ghost btn--sm" href="https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/${esc(encodeURIComponent(JSON.stringify(obtainiumApp)))}" rel="noopener" data-track="obtainium">${t('Add to Obtainium')}</a><p class="fine">${t('Obtainium installs each new version from the GitHub releases as it comes out, signed with the same certificate.')}</p></div>`
    : '';
  return {
    path: '/download/',
    title: 'Download Car Droid',
    description: 'The Car Droid app for Android 11 and newer and Car Droid Flasher for your computer, from the project’s GitHub releases, with SHA-256 checksums.',
    jsonld: [softwareLd(rel), breadcrumbLd('Download', '/download/')],
    body: `
<section class="page-head">
  <div class="wrap">
    <h1>${t('Download Car Droid')}</h1>
    <p class="page-head__lead">${t('Every file comes from the project’s releases on GitHub, built from the public source code. Check its SHA-256 checksum before you open it.')}</p>
    ${version}
  </div>
</section>
<div class="wrap downloads">
  ${none}
  ${group('app', 'The app', 'For the phone: Android 11 or newer. Install the APK, then follow the guide in the app.', cert + obtainium)}
  ${group('flasher', 'Car Droid Flasher', 'For the computer, once per key: backs the key up, builds Car Droid from that backup and flashes it. Needed only for full screen with a key.', `<p class="fine">${th('On Windows the key in recovery mode needs the WinUSB driver, installed once with Zadig; on macOS, open the app the first time with a right click and Open. The macOS builds are new and have not yet run on a real Mac: <a href="{repo}/issues">reports are welcome</a>.', { repo: REPO })}</p>`)}
  ${group('tools', 'Desk tools', 'For developers and testers: the car emulator, the key tool and the key agent’s desk build.')}

  <section class="verify" aria-labelledby="verify-title">
    <h2 id="verify-title">${t('Check a download')}</h2>
    <p>${t('Compare the checksum your computer prints with the one on this page and on the release. If they differ, do not open the file.')}</p>
    <dl class="cmds">
      <div><dt>Windows (PowerShell)</dt><dd><code>Get-FileHash .\\${esc('<file>')} -Algorithm SHA256</code></dd></div>
      <div><dt>macOS</dt><dd><code>shasum -a 256 ${esc('<file>')}</code></dd></div>
      <div><dt>Linux</dt><dd><code>sha256sum ${esc('<file>')}</code></dd></div>
      <div><dt>${t('Android APK signature')}</dt><dd><code>apksigner verify --print-certs ${esc('<file>.apk')}</code></dd></div>
    </dl>
    <p class="fine">${th('Each release also carries a <code>SHA256SUMS</code> file. To build everything yourself, follow the <a href="{repo}#building">build instructions</a>.', { repo: REPO })}</p>
  </section>

  <section class="next" aria-labelledby="next-title">
    <h2 id="next-title">${t('After the download')}</h2>
    <ol class="steps">
      <li><strong>${t('Install the app')}</strong><span>${t('Open the APK on the phone. If Android asks, allow your browser or file manager to install apps.')}</span></li>
      <li><strong>${t('Follow the guide')}</strong><span>${t('The app shows one step at a time: safety terms, permissions, developer options and a one-time pairing at home.')}</span></li>
      <li><strong>${t('In the car')}</strong><span>${t('Open Car Droid among Android Auto’s apps, or tap Show on the car with a key. Set it up while parked.')}</span></li>
    </ol>
    <p><a class="link" href="/manual/">${t('Read the full manual')}</a></p>
  </section>
</div>
`,
  };
}

// ---------------------------------------------------------------------------------------------
// FAQ

export const FAQ = [
  ['Does Car Droid need root?', 'No. Car Droid uses Android’s own wireless debugging to start a small helper with the rights of the debugging shell, the rights a computer has over adb. The phone’s system is not modified, and turning developer options off stops the helper.'],
  ['Do I need an Android box for the car?', 'No. Car Droid runs your phone’s own apps on the phone, with its processor, graphics and mobile data, and shows them on the car’s screen. Android boxes for the car add a second Android with its own apps and accounts, usually on a budget processor. Inside Android Auto the app is all you need; a Car Droid key, for full screen, only passes the picture on.'],
  ['Do I need special hardware?', 'No. Inside Android Auto, the app is all you need, on any car with Android Auto and a touchscreen, by cable or wireless. A Car Droid key, a supported wireless adapter flashed once, is only for full screen.'],
  ['Can I watch videos while driving?', 'No. The driver must never watch the screen while driving. Car Droid pauses video while the car moves. Passenger mode keeps it playing for passengers only; it is off by default and you turn it on yourself, where the law allows it.'],
  ['Is Car Droid on Google Play?', 'No. Google Play accepts Android Auto apps only in set categories, such as navigation, media and messaging, and a launcher that opens any app on the car’s screen is not one of them. Car Droid is distributed outside Google Play, as an APK from the project’s GitHub releases, with a checksum for every file.'],
  ['Which phones does it work with?', 'Android 11 or newer. Desktop mode needs a phone that has one, such as Samsung DeX.'],
  ['Which streaming services work?', 'The Watch panel opens the services’ websites with the phone’s protected playback, so a service plays where its own rules allow a phone’s browser. NOW plays in tests; Netflix refuses, so it is not offered. Others depend on the service and your country.'],
  ['Does it work with CarPlay?', 'No. Car Droid is for Android phones and Android Auto. Flashing removes CarPlay from the adapter to make room, so a Car Droid key works with Android Auto only.'],
  ['Can I go back to the original adapter software?', 'Yes. Car Droid Flasher saves a full, verified backup of the key before it writes anything, and Restore a backup writes it back to that same key at any time.'],
  ['Does Car Droid collect my data?', 'No. The app has no account and sends no analytics or advertising data. It talks to the key or to Android Auto, and to the websites you open. To draw the streaming services’ icons it asks Google’s public icon service, which sees your IP address and the service’s web address. To look for its own updates (you can turn this off) it asks GitHub for its latest release.'],
  ['How much does it cost?', 'Nothing. Car Droid is free software under the GNU GPL 3.0 or later. A Car Droid key is a wireless adapter you buy yourself and flash once.'],
  ['Why does it ask for developer options?', 'Wireless debugging, under developer options, is how Car Droid starts its helper without root. You pair it once at home; after that the helper starts by itself, in the car too.'],
  ['Is Car Droid made by Google?', 'No. Car Droid is an independent open-source project, not affiliated with or endorsed by Google. It works with Android Auto as any phone does.'],
];

function faqList(items) {
  // Each question is tracked by its English wording, the same in every language.
  const key = (q) => q.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 90);
  return `<div class="qa">${items.map(([q, a]) => `<details data-faq="${key(q)}"><summary>${t(q)}${icon('expand', 'icon qa__chev')}</summary><p>${t(a)}</p></details>`).join('')}</div>`;
}

function faq() {
  return {
    path: '/faq/',
    title: 'Questions about Car Droid',
    description: 'Answers about Car Droid: root, phones and cars, Google Play, streaming services, safety and passenger mode, CarPlay, privacy and cost.',
    jsonld: [faqLd(FAQ), breadcrumbLd('FAQ', '/faq/')],
    body: `
<section class="page-head">
  <div class="wrap">
    <h1>${t('Questions')}</h1>
    <p class="page-head__lead">${th('Not here? Read the <a href="/manual/">manual</a> or <a href="{repo}/issues">ask on GitHub</a>.', { repo: REPO })}</p>
  </div>
</section>
<section class="band band--tight">
  <div class="wrap"><div class="faq">${faqList(FAQ)}</div></div>
</section>
`,
  };
}

// ---------------------------------------------------------------------------------------------
// Structured data

function softwareLd(rel = release()) {
  const o = {
    '@context': 'https://schema.org',
    '@type': 'SoftwareApplication',
    name: 'Car Droid',
    url: `${SITE}/`,
    applicationCategory: 'UtilitiesApplication',
    applicationSubCategory: 'Car launcher',
    operatingSystem: 'Android 11 or newer',
    description: tr('Any Android app, the web and your streaming services on your car’s screen, with touch. Works with Android Auto over USB or wireless, without root. Free.'),
    image: `${SITE}/cards/home-en.png`,
    license: 'https://www.gnu.org/licenses/gpl-3.0.html',
    isAccessibleForFree: true,
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'EUR' },
    sameAs: [REPO],
    inLanguage: language().code,
  };
  if (rel.version) {
    o.softwareVersion = rel.version;
    const apk = rel.files.find((f) => f.kind === 'app');
    if (apk) o.downloadUrl = `${REPO}/releases/download/${rel.version}/${apk.name}`;
  }
  return o;
}

function sourceLd() {
  return { '@context': 'https://schema.org', '@type': 'SoftwareSourceCode', name: 'Car Droid', codeRepository: REPO, license: 'https://www.gnu.org/licenses/gpl-3.0.html', programmingLanguage: ['Kotlin', 'Rust'] };
}

function websiteLd() {
  return { '@context': 'https://schema.org', '@type': 'WebSite', name: 'Car Droid', url: `${SITE}/`, inLanguage: language().code };
}

function faqLd(items) {
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    mainEntity: items.map(([q, a]) => ({ '@type': 'Question', name: tr(q), acceptedAnswer: { '@type': 'Answer', text: tr(a) } })),
  };
}

function breadcrumbLd(name, path) {
  return {
    '@context': 'https://schema.org',
    '@type': 'BreadcrumbList',
    itemListElement: [
      { '@type': 'ListItem', position: 1, name: 'Car Droid', item: `${SITE}${href('/')}` },
      { '@type': 'ListItem', position: 2, name: tr(name), item: `${SITE}${href(path)}` },
    ],
  };
}

/** The translated pages, built in the current language. */
export const translatedPages = () => [home(), howItWorks(), safety(), download(), faq()];
export { mark };
