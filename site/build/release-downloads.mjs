#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * Release downloads into Google Analytics: GitHub counts every download of every release file
 * (from the website, the forums or a direct link), and this sends the new ones since the last run
 * as `release_download` events through GA4's Measurement Protocol, one event per download, with
 * the file's name, kind, system, architecture and version. Nothing about the people downloading is
 * known or sent: the events come from one synthetic client.
 *
 *   node site/build/release-downloads.mjs <state.json>
 *
 * Needs GA_MEASUREMENT_ID (the site's G-… ID) and GA_API_SECRET (GA4: Admin, Data streams, the web
 * stream, Measurement Protocol API secrets). <state.json> keeps the counts already sent (the Stats
 * workflow keeps it in its cache); without it, the first run sends every download so far.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { REPO_SLUG, classify } from './release.mjs';

const statePath = process.argv[2];
if (!statePath) {
  console.error('usage: release-downloads.mjs <state.json>');
  process.exit(2);
}
const { GA_MEASUREMENT_ID: id, GA_API_SECRET: secret, GITHUB_TOKEN: token } = process.env;
const dryRun = !id || !secret;
if (dryRun) console.log('GA_MEASUREMENT_ID or GA_API_SECRET is not set: counting only, nothing sent.');

const github = async (path) => {
  const headers = { Accept: 'application/vnd.github+json', 'User-Agent': 'car-droid-stats' };
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(`https://api.github.com/repos/${REPO_SLUG}/${path}`, { headers });
  if (!res.ok) throw new Error(`GitHub ${path}: HTTP ${res.status}`);
  return res.json();
};

const releases = [];
for (let page = 1; ; page++) {
  const batch = await github(`releases?per_page=100&page=${page}`);
  releases.push(...batch);
  if (batch.length < 100) break;
}

const before = existsSync(statePath) ? JSON.parse(readFileSync(statePath, 'utf8')) : {};
const after = {};
const events = [];
const MAX_PER_FILE = 5000; // a run never floods GA, whatever happened since the last
for (const rel of releases) {
  if (rel.draft) continue;
  const version = String(rel.tag_name ?? '').replace(/^v(?=\d)/, '');
  for (const a of rel.assets ?? []) {
    const key = `${rel.tag_name}/${a.name}`;
    after[key] = a.download_count;
    // Only the files people install: release.json (which every site build reads) and the
    // checksums are bookkeeping.
    const kind = classify(a.name);
    const fresh = Math.min(a.download_count - (before[key] ?? 0), MAX_PER_FILE);
    if (!kind || fresh <= 0) continue;
    const params = { file_name: a.name, file_kind: kind.kind, file_os: kind.os, file_arch: kind.arch, file_version: version, engagement_time_msec: 1 };
    for (let i = 0; i < fresh; i++) events.push({ name: 'release_download', params });
    console.log(`${key}: ${fresh} new (${a.download_count} in all)`);
  }
}

if (!dryRun) {
  // At most 25 events per request (the Measurement Protocol's limit), EU endpoint.
  for (let i = 0; i < events.length; i += 25) {
    const res = await fetch(`https://region1.google-analytics.com/mp/collect?measurement_id=${encodeURIComponent(id)}&api_secret=${encodeURIComponent(secret)}`, {
      method: 'POST',
      body: JSON.stringify({ client_id: 'release-downloads.1', non_personalized_ads: true, events: events.slice(i, i + 25) }),
    });
    if (!res.ok) throw new Error(`Measurement Protocol: HTTP ${res.status}`);
  }
}
console.log(`${events.length} new downloads${dryRun ? ' counted' : ' sent to Google Analytics'}.`);
// Only a run that sent them (or had nothing to send) moves the counts on.
if (!dryRun || events.length === 0) {
  mkdirSync(dirname(statePath), { recursive: true });
  writeFileSync(statePath, `${JSON.stringify(after, null, 1)}\n`);
}
