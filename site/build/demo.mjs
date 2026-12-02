// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * The home page's car screen: real captures of Car Droid's car launcher (site/public/media/demo-*),
 * one per mode, behind tabs, and a Simulate driving switch that shows what the car sees while it
 * moves. Without scripts it is the launcher's picture alone; site.js wires the controls.
 */
import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { t } from './i18n.mjs';

const media = join(dirname(fileURLToPath(import.meta.url)), '..', 'public', 'media');

export const MODES = [
  ['launcher', 'Launcher', 'Car Droid’s launcher: the rail on the driver’s side, search, the apps you opened and the Watch panel'],
  ['split', 'Split screen', 'Split screen: a map on the driver’s side and another app beside it'],
  ['float', 'Floating window', 'A map in a floating window over a music app'],
  ['watch', 'Watch', 'The Watch panel with streaming services, marked for passengers only'],
];

export function carDemo() {
  const modes = MODES.filter(([id]) => existsSync(join(media, `demo-${id}.webp`)));
  const tabbed = modes.length > 1;
  const shots = modes.map(([id, , alt], i) => `<img class="demo__shot" id="demo-${id}" data-mode="${id}"${tabbed ? ` role="tabpanel" aria-labelledby="demo-tab-${id}"` : ''} src="/media/demo-${id}.webp" width="1280" height="720" alt="${t(alt)}"${i === 0 ? ' fetchpriority="high"' : ' loading="lazy"'} decoding="async"${i === 0 ? '' : ' hidden'}>`).join('');
  const tabs = tabbed
    ? `<div class="demo__tabs" role="tablist" aria-label="${t('What the car shows')}">${modes.map(([id, label], i) => `<button type="button" role="tab" id="demo-tab-${id}" aria-controls="demo-${id}" data-mode="${id}" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}">${t(label)}</button>`).join('')}</div>`
    : '';
  return `<figure class="demo" data-drive="parked">
      <div class="demo__controls">
        ${tabs}
        <button type="button" class="demo__drive" role="switch" aria-checked="false"><span class="demo__track" aria-hidden="true"><i></i></span><span class="demo__label">${t('Simulate driving')}</span></button>
      </div>
      <div class="demo__bezel"><div class="demo__screen">
        ${shots}
        <img class="demo__paused" src="/media/demo-paused.webp" width="1280" height="720" alt="${t('While the car moves: Car Droid’s picture paused, with the message Paused while the car moves')}" loading="lazy" decoding="async">
      </div></div>
      <figcaption class="demo__note" aria-live="polite" data-parked="${t('Real captures of Car Droid with a 1280 by 720 car screen to itself, as a Car Droid key gives it. Inside Android Auto it opens in the map area.')}" data-driving="${t('While the car moves, unless passenger use is allowed: inside Android Auto the picture pauses and the sound keeps playing; with a key, the screen goes back to Android Auto.')}">${t('Real captures of Car Droid with a 1280 by 720 car screen to itself, as a Car Droid key gives it. Inside Android Auto it opens in the map area.')}</figcaption>
    </figure>`;
}
