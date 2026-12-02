// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * Visitor statistics, and later ads: off unless the build is given them. In CI they are the
 * repository's Actions variables (Settings, Secrets and variables, Actions, Variables), passed by
 * .github/workflows/site.yml; nothing here is secret, and nothing personal lives in the code.
 *
 *   CARDROID_GA_ID        Google Analytics 4 measurement ID (G-…): a consent banner, and Analytics
 *                         only after a visitor's yes. Stays off without the two below.
 *   CARDROID_PUBLISHER    who publishes the site and decides about the data (a name or a company),
 *                         named on the privacy and legal pages, as the law asks of a site that
 *                         collects personal data.
 *   CARDROID_CONTACT      the publisher's email address, on the legal page.
 *   CARDROID_PRIVACY_CONTACT  an email address for privacy requests, on the privacy page (else the
 *                         one above).
 *   CARDROID_ADSENSE_ID   AdSense publisher ID (pub-…): writes ads.txt. Serving ads in the EEA and
 *                         the UK needs a Google-certified consent tool (site/README.md, "Ads").
 */
const env = (name) => (process.env[name] ?? '').trim();

function config() {
  const gaId = env('CARDROID_GA_ID');
  const publisher = env('CARDROID_PUBLISHER');
  const contact = env('CARDROID_CONTACT');
  const privacyContact = env('CARDROID_PRIVACY_CONTACT') || contact;
  const adsense = env('CARDROID_ADSENSE_ID').replace(/^ca-/, '');
  if (gaId && !/^G-[A-Z0-9]{4,16}$/.test(gaId)) throw new Error(`CARDROID_GA_ID "${gaId}" is not a Google Analytics 4 measurement ID (G-…)`);
  const email = /^[^\s@<>"]+@[^\s@<>"]+\.[a-z]{2,}$/i;
  if (contact && !email.test(contact)) throw new Error(`CARDROID_CONTACT "${contact}" is not an email address`);
  if (privacyContact && !email.test(privacyContact)) throw new Error(`CARDROID_PRIVACY_CONTACT "${privacyContact}" is not an email address`);
  // Analytics collects personal data: the privacy page must name the publisher and a contact.
  // Without them it stays off, with a warning, and the site still deploys.
  let analytics = gaId;
  if (gaId && (!publisher || !contact)) {
    const msg = 'CARDROID_GA_ID is set but CARDROID_PUBLISHER or CARDROID_CONTACT is not: Analytics stays off until both are set.';
    console.warn(process.env.GITHUB_ACTIONS ? `::warning::${msg}` : `warning: ${msg}`);
    analytics = '';
  }
  if (adsense && !/^pub-\d{10,20}$/.test(adsense)) throw new Error(`CARDROID_ADSENSE_ID "${adsense}" is not an AdSense publisher ID (pub-…)`);
  return { gaId: analytics || null, publisher: publisher || null, contact: contact || null, privacyContact: privacyContact || null, adsense: adsense || null };
}

export const SITE_CONFIG = config();

/** The origins the content security policy adds for Analytics (Google's list for GA4). */
export function cspExtra() {
  if (!SITE_CONFIG.gaId) return { script: [], connect: [], img: [] };
  return {
    script: ['https://www.googletagmanager.com'],
    connect: ['https://*.google-analytics.com', 'https://*.analytics.google.com', 'https://*.googletagmanager.com'],
    img: ['https://*.google-analytics.com', 'https://*.googletagmanager.com'],
  };
}

/** ads.txt for AdSense, when an AdSense publisher ID is given. */
export const adsTxt = () => (SITE_CONFIG.adsense ? `google.com, ${SITE_CONFIG.adsense}, DIRECT, f08c47fec0942fa0\n` : null);
