# cardroid.cc

Car Droid's website: static pages prerendered by a Node script (no dependencies, no bundler), on
the brand's tokens (`web/tokens.css`, generated from `assets/brand`). Six languages, light and
dark themes following the system by default, structured data, a sitemap with every language,
`llms.txt` and every page as Markdown for assistants and agents.

```sh
node site/build/build.mjs                 # site/dist/
python3 -m http.server -d site/dist 8765  # preview at http://127.0.0.1:8765/
node --test site/build/check.mjs          # translations, copy rules, links, cards, structured data
```

Node 22 or newer. `_headers` and `_redirects` in `dist/` are the formats Cloudflare's static assets
read (a strict content security policy: no third-party requests, except Google Analytics after a
visitor's yes when it is configured; the one inline script is allowed by its hash).

## Layout

| Path | What |
| --- | --- |
| `build/pages.mjs` | the translated pages (home, how it works, safety, download, FAQ), written in English |
| `build/static-pages.mjs` | the English-only pages: the manual (rendered from `MANUAL.md`), legal notice, privacy, licence, 404 |
| `build/layout.mjs` | the shell: head metadata, header with theme and language pickers, footer with the legal notice |
| `build/demo.mjs` | the home page's car screen: captures behind tabs, and the Simulate driving switch |
| `build/i18n.mjs`, `build/langs.mjs`, `i18n/*.json` | languages; each table maps an English string to its translation |
| `build/release.mjs`, `data/release.json` | the release the download page lists, fetched from GitHub (see below) |
| `build/brands.mjs` | the services' and apps' marks (from Simple Icons, CC0; the marks belong to their owners), else a monogram |
| `build/md.mjs` | MANUAL.md to HTML, and each built page back to Markdown (`/index.md`, `/faq.md`, `llms-full.txt`) |
| `build/cards.mjs` | renders the social cards and PNG icons with headless Chrome into `public/` (committed) |
| `build/fonts.mjs` | subsets the brand's fonts to WOFF2 into `public/fonts/` (committed; needs fontTools and brotli) |
| `src/` | `site.css`, `site.js`, `fonts.css`, `icons.svg` (Material Icons, Apache 2.0; GitHub mark, CC0) |
| `public/` | copied as is: fonts, `media/` (captures of the real app, WebP), `cards/`, icons |

## Copy

Written once in English; every sentence goes through `t()` or `th()`. House rules, held by
`check.mjs` where a machine can: no em dashes and no exclamation marks in shipped copy, only claims
of what ships (anything unbuilt is "planned"), "Android Auto" only as a compatibility statement and
never in a headline of ours; third-party marks only to name what Car Droid works with (the legal
page lists their owners). The legal pages and the manual stay in English in every language.

The Watch panel's services on the home page come from the app's own list,
`apps/companion/core/src/main/resources/streaming-sites.tsv`: for each language its country's
services (`COUNTRIES` in `build/pages.mjs`) between the big worldwide ones. Add a service there, not
here, and the app and the site agree.

After changing English copy: `node site/build/check.mjs --strings` writes `i18n/source.json`, then
each `i18n/<code>.json` needs the new strings (the test names what a table lacks), then
`node site/build/cards.mjs --all` when a title changed.

**Adding a language:** a line in `build/langs.mjs` and a complete `i18n/<code>.json`; the fonts cover
Latin scripts (add the script's range in `build/fonts.mjs` for others).

## Pictures

`public/media/` holds captures of the real app, taken on the Android emulator (`demo-*` and `car-*`:
the car launcher at 1280x720 and 800x480, drawn by the debug builds' `CarDemoActivity`, see
AGENTS.md; `car-tour.mp4`: a 15-second screen recording; `phone-*`: the phone app, 540 pixels wide)
and of Car Droid Flasher (its own `CARDROID_FLASHER_SHOT`, the Windows build under Wine), converted to
WebP (`ffmpeg -i in.png -c:v libwebp -quality 86 out.webp`). The apps on the emulator's car screens
run without signed-in accounts. Nothing in them may identify a person, an account or a device: no
accounts, notifications or anyone's real location (maps show the emulator's default position). The
home page's car screen shows a tab per `demo-<mode>.webp` that exists.

## Releases and checksums

The build reads the latest release of `Emulator000/car-droid` from GitHub's API
(`build/release.mjs`): every file with its size, download address and SHA-256. When the release
carries `release.json` (the manifest `contrib/release/build.sh` writes), its kinds and systems are
used and each checksum is checked against GitHub's own; otherwise files are classified by their
names. Publishing a release builds and deploys the site again (`.github/workflows/site.yml`). Offline
(`CARDROID_RELEASE_OFFLINE=1`) or when GitHub cannot be reached, the build falls back to
`data/release.json` (`node site/build/release-sync.mjs --github` refreshes it);
`CARDROID_RELEASE_JSON=<file>` previews another manifest. `GITHUB_TOKEN` raises the API's rate
limit. With no release the page says the first one is being prepared; checksums are never written by
hand, and visitors' browsers never contact GitHub for this.

## Analytics, the publisher and ads

Off unless the build is given them, as the repository's Actions variables (Settings, Secrets and
variables, Actions, Variables; `site/build/analytics.mjs`):

| Variable | What it turns on |
| --- | --- |
| `CARDROID_GA_ID` | Google Analytics 4 (`G-…`): a consent banner, and Analytics only after a yes |
| `CARDROID_PUBLISHER`, `CARDROID_CONTACT` | the publisher and its contact address on the legal and privacy pages; Analytics, which collects personal data, stays off until both are set |
| `CARDROID_PRIVACY_CONTACT` | the address for privacy requests on the privacy page (else `CARDROID_CONTACT`) |
| `CARDROID_ADSENSE_ID` | `ads.txt` for AdSense (`pub-…`) |

Before consent nothing is loaded from Google and no cookie is set; Reject and Accept weigh the same;
*Cookie settings* in the footer changes the choice (a no is asked again after six months, a yes
after a year); Global Privacy Control counts as a no. Consent Mode keeps every ads signal denied.
The privacy page describes Analytics only when it is on. In Google Analytics: keep Google signals
off and set data retention to 14 months, as the privacy page says.

**What is counted.** With consent, besides page views: `file_download` (a release file's link on
the download page, with `file_name`, `file_kind`, `file_os`, `file_arch`, `file_version` and
`link_url`), `cta` (the main buttons, by `cta`), `copy_checksum`, `demo_tab` (`mode`), `demo_drive`
(`driving`), `faq_open` (`question`, its English wording) and `language_choice` (`language`): any
element with `data-track` sends its event, its other `data-*` values as parameters (`src/site.js`).
Every download of a release file, from anywhere, also reaches Analytics once a day as
`release_download` events, one per download, from GitHub's own counts (`.github/workflows/stats.yml`
and `build/release-downloads.mjs`; needs the `GA_API_SECRET` secret, a Measurement Protocol secret of
the web stream). In Google Analytics, register the parameters above as event-scoped custom
dimensions (Admin, Custom definitions) to report on them.

**Ads, later.** Serving AdSense ads to visitors in the EEA, the UK and Switzerland needs a
consent tool certified by Google (IAB TCF): turn on Google's own *Privacy & messaging* in AdSense,
which also asks for Analytics, then replace this banner with it, add AdSense's script and its
origins to the content security policy in `build/build.mjs`, and set `CARDROID_ADSENSE_ID`.

## Deploying

`.github/workflows/site.yml` checks, builds and deploys the site to Cloudflare as Workers static
assets (`wrangler.jsonc`: no Worker code, the `cardroid.cc` and `www.cardroid.cc` custom domains)
on every change to the site on `main`, on every release and by hand (`gh workflow run site.yml`).
It needs the repository secrets `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN`, a token with:

| Scope | Permission | For |
| --- | --- | --- |
| Account | Workers: Admin (product level) | creating the site's Worker on the first deploy (Editor, or Workers Scripts: Edit, only updates an existing Worker) |
| Account | Account Settings: Read | wrangler's own account check |
| Zone `cardroid.cc` | Zone: Read, DNS: Edit, SSL and Certificates: Edit, Workers Routes: Edit | the custom domains, their records and certificates |

By hand: `node site/build/build.mjs && cd site && npx wrangler deploy`. Any static host works too:
serve `site/dist`.
