// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The release the download page lists, fetched when the site is built from the latest GitHub
 * release of the project (rebuilt by .github/workflows/site.yml whenever a release is published):
 *
 * 1. `CARDROID_RELEASE_JSON=<file>`: that manifest, for a preview (nothing is fetched).
 * 2. GitHub's API, `releases/latest`: when the release carries `release.json` (the manifest
 *    contrib/release/build.sh writes) its kinds, systems and checksums are used, each checksum
 *    checked against the one GitHub computed for the file; otherwise each file is classified by
 *    its name (`cardroid-<version>.apk`, `cardroid-flasher-…-<os>-<arch>`,
 *    `cardroid-desk-tools-…-<os>-<arch>`) with GitHub's checksum. `GITHUB_TOKEN` raises the
 *    API's rate limit; `CARDROID_RELEASE_OFFLINE=1` skips the request.
 * 3. Offline, or GitHub unreachable: site/data/release.json (`node site/build/release-sync.mjs`).
 *
 * With no release yet, the page says the first one is being prepared: checksums are never made up.
 */
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const REPO_SLUG = 'Emulator000/car-droid';
const DATA = join(dirname(fileURLToPath(import.meta.url)), '..', 'data', 'release.json');
const KINDS = ['app', 'flasher', 'tools'];
const SYSTEMS = ['android', 'windows', 'macos', 'linux'];

let cached = null;

/** The release, once loaded; before [loadRelease], the committed manifest. */
export function release() {
  cached ??= normalise(readManifest(process.env.CARDROID_RELEASE_JSON ?? DATA), 'site/data/release.json');
  return cached;
}

/** Loads the release for a build: a given manifest, GitHub's latest, or the committed one. */
export async function loadRelease() {
  if (process.env.CARDROID_RELEASE_JSON) return release();
  if (process.env.CARDROID_RELEASE_OFFLINE !== '1') {
    try {
      const fetched = await fromGitHub();
      if (fetched) {
        cached = normalise(fetched, `GitHub ${REPO_SLUG}`);
        console.log(`release: ${cached.version ?? 'none yet'} from GitHub (${cached.files.length} files)`);
        return cached;
      }
    } catch (e) {
      console.warn(`release: GitHub not reached (${e.message}), using site/data/release.json`);
    }
  }
  return release();
}

function readManifest(file) {
  return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
}

async function get(url, accept = 'application/vnd.github+json') {
  const headers = { Accept: accept, 'User-Agent': 'car-droid-site-build', 'X-GitHub-Api-Version': '2022-11-28' };
  if (process.env.GITHUB_TOKEN && url.startsWith('https://api.github.com/')) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  const res = await fetch(url, { headers, signal: AbortSignal.timeout(15_000) });
  return res;
}

/** The latest release as a manifest; `{}` when the project has none yet. */
async function fromGitHub() {
  const res = await get(`https://api.github.com/repos/${REPO_SLUG}/releases/latest`);
  if (res.status === 404) return {};
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const rel = await res.json();
  const assets = rel.assets ?? [];
  const digestOf = (a) => (/^sha256:([0-9a-f]{64})$/.exec(a.digest ?? '') ?? [])[1] ?? null;
  const version = String(rel.tag_name ?? '').replace(/^v(?=\d)/, '') || null;
  const base = { version, tag: rel.tag_name, date: (rel.published_at ?? '').slice(0, 10) || null, repo: REPO_SLUG };

  const manifestAsset = assets.find((a) => a.name === 'release.json');
  if (manifestAsset) {
    // The API's address of the asset: it takes the token, so a private repository's works too.
    const r = await get(manifestAsset.url, 'application/octet-stream');
    if (!r.ok) throw new Error(`release.json: HTTP ${r.status}`);
    const m = await r.json();
    const files = (m.files ?? []).map((f) => {
      const a = assets.find((x) => x.name === f.name);
      if (!a) throw new Error(`release.json lists ${f.name}, which the release does not carry`);
      const digest = digestOf(a);
      if (digest && digest !== f.sha256) throw new Error(`${f.name}: release.json and GitHub disagree on its SHA-256`);
      return { ...f, size: a.size, url: a.browser_download_url };
    });
    return { ...base, version: m.version ?? version, apkCertSha256: m.apkCertSha256 ?? null, files };
  }

  const files = [];
  for (const a of assets) {
    const kind = classify(a.name);
    const sha256 = digestOf(a);
    if (!kind || !sha256) continue;
    files.push({ name: a.name, ...kind, size: a.size, sha256, url: a.browser_download_url });
  }
  return { ...base, files };
}

/** A release file's kind, system and architecture from its name; null for anything else. */
export function classify(name) {
  if (/^cardroid-[^/]*\.apk$/.test(name)) return { kind: 'app', os: 'android', arch: 'universal' };
  const m = /^cardroid-(flasher|desk-tools)-.+-(linux|windows|macos)-([a-z0-9_]+)\.(zip|tar\.gz)$/.exec(name);
  if (!m) return null;
  return { kind: m[1] === 'flasher' ? 'flasher' : 'tools', os: m[2], arch: m[3] };
}

function normalise(raw, from) {
  const files = Array.isArray(raw.files) ? raw.files.map((f) => ({ ...f })) : [];
  for (const f of files) {
    if (!/^[0-9a-f]{64}$/.test(f.sha256 ?? '')) throw new Error(`${from}: ${f.name} has no valid SHA-256`);
    if (!KINDS.includes(f.kind)) throw new Error(`${from}: ${f.name} has an unknown kind ${f.kind}`);
    if (!SYSTEMS.includes(f.os)) throw new Error(`${from}: ${f.name} has an unknown system ${f.os}`);
  }
  const order = Object.fromEntries(SYSTEMS.map((s, i) => [s, i]));
  files.sort((a, b) => (order[a.os] ?? 9) - (order[b.os] ?? 9) || String(a.arch).localeCompare(String(b.arch)));
  const version = raw.version ?? null;
  return {
    version,
    tag: raw.tag ?? version,
    date: raw.date ?? null,
    repo: raw.repo ?? REPO_SLUG,
    apkCertSha256: raw.apkCertSha256 ?? null,
    files: version ? files : [],
  };
}
