# Contributing to Car Droid

Thanks for helping. Car Droid is free software under the GPL-3.0-or-later; by contributing you agree
that your contribution is released under the same licence.

## Reporting how it works in your car

The most useful thing you can send: a **car compatibility report** (New issue, *Car compatibility
report*), good or bad. It says which cars, head units, phones and Android versions work, and how.

## Reporting a problem

Open an issue with what you did, what you expected and what happened instead. Say which way you use
Car Droid (inside Android Auto, or full screen with a key), the app's version, your phone's Android
version, and the car or radio if it matters. The app's debug page (ten quick taps on the version at
the bottom of the app) shows logs you can attach. **Remove anything personal first**: accounts,
locations, phone numbers, Wi-Fi names, serial numbers, MAC addresses.

Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## Changing the code

1. Read [AGENTS.md](AGENTS.md): its rules apply to every change (no device data or certificates in
   git, nothing personal, passenger mode only on purpose, where borrowed code may come from).
2. Build and test as [docs/development.md](docs/development.md) shows. Before a pull request:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   (cd apps/companion && ./gradlew :core:test :app:assembleDebug)
   node --test site/build/check.mjs     # when the website changed
   ```

3. Keep a pull request to one change, with tests for behaviour that changed. Decisions the app makes
   belong in `apps/companion/core` (plain Kotlin, tested on the JVM); protocol and agent logic in the
   sans-IO crates, tested without hardware.

## Adding a key

Keys are recognised by behaviour, and everything model-specific lives in a profile:
`profiles/devices/` and `profiles/keys/<key>/`. A new key needs a verified backup before anything is
written to it (rule 6 in AGENTS.md), and its pull request must not include the backup or anything
read from a real device.

## Translations

The website's languages are tables in `site/i18n/<code>.json`, keyed by the English. Improvements
from native speakers are very welcome; `node --test site/build/check.mjs` checks a table is complete.
