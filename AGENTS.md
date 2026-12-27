# AGENTS.md

Guidance for contributors and AI coding agents working in this repository. Read `README.md` for
what the project is and `docs/development.md` for building and testing every part.

## Golden rules

1. **Never commit device data.** Dumps, backups, USB or protocol captures, firmware images,
   Bluetooth pairing databases, link keys, MAC addresses and serial numbers stay out of git, in the
   ignored folders (`backup/`, `dumps/`, `captures/`, `local/`). A test that needs protocol data
   gets a synthetic fixture.
2. **Never commit certificates or private keys.** Android Auto TLS material is provided at runtime,
   from a path outside the repository or from `local/`. The app's upload key lives in
   `local/signing/`; release files go to `dist/` and from there to GitHub releases, never into git.
3. **Nothing personal in a public repository.** Code, comments, docs, test data and commit messages
   state technical facts in general terms ("some head units read one frame per USB transfer"),
   never a contributor's own phone, car, accounts, home paths, machines, dates of test drives or
   other private details. Test values are synthetic.
4. **No AI attribution in commits.** No `Co-Authored-By` trailers or other lines attributing a
   commit to an AI assistant.
5. **Generic first.** Never write code that only works with one key model. Recognise devices by
   behaviour (the AOA `GET_PROTOCOL` probe, interface layout), never by a hardcoded vendor/product
   ID list. Device-specific timing or quirks go in a device profile.
6. **Back up before writing to a device.** Reading is fine. Anything that could change a device's
   persistent state requires a verified backup first (`backup/<date>-<label>/` with its SHA-256).
7. **Driving status by default, passenger mode only on purpose.** Mirroring follows the driving
   status the car reports (its speed when the car never reports "parked"). Video while the car
   moves is allowed only through the explicit, documented passenger mode (`video_while_driving`),
   off in every default; never turn it on implicitly or hide it. Android Auto always receives the
   car's real driving status. Inside Android Auto (no key) Car Droid follows the speed Android Auto
   reports, unknown counting as moving, and passenger use is on only after the user's yes to a
   question of its own, never folded into the general terms.
8. **Know where borrowed code comes from.** The project is GPL-3.0-or-later. Compatible sources:
   aasdk (GPL-3.0-or-later), android-auto (LGPL-3.0-or-later), WirelessAndroidAutoDongle (MIT),
   scrcpy (Apache-2.0), libadb-android (GPL-3.0-or-later or Apache-2.0). **aa-proxy-rs is
   GPL-2.0-only** and cannot be combined with GPL-3.0: learn from it, never copy from it. Keep the
   copyright notices and name the source project, file and commit in a comment and in the commit
   message. Prefer code of our own or permissive sources (MIT, Apache-2.0, BSD, OFL for fonts); a
   new GPL or LGPL borrowing needs the maintainers' agreement first.

## Repository layout

```
crates/cardroid-protocol/   sans-IO protocol core (frames, TLS, messages; head-unit and phone roles)
crates/cardroid-headunit/   head-unit state machine, car profiles, async session driver
crates/cardroid-usb/        candidate detection, AOA switch, accessory IO, consent, device profiles
crates/cardroid-fakephone/  scripted phone for tests (synthetic H.264 via openh264)
crates/cardroid-key/        key flash layout, verified backups, dump/flash/restore, xfel backend,
                            SquashFS unpack/pack, patch recipes, OTA reading, whole-image builds
                            (squashfs-tools on Linux, in memory elsewhere: memfs.rs), vendor profiles
crates/cardroid-keyagent/   sans-IO key agent core, driver and side channel
crates/cardroid-screens/    the key's screens, custom pictures, H.264 encoding, the brand's pictures
crates/cardroid-brand/      the brand's tokens and palettes, generated for every target
apps/key-tool/              cardroid-key, the command line tool for keys
apps/key-agent/             cardroid-key-agent, the agent's PC (desk) build and its key build
apps/flasher/               cardroid-flasher, Car Droid Flasher (eframe) over cardroid-key
apps/mirror-standin/        plays the app's side channel with a test pattern
apps/companion/             the Android app (Gradle): :core plain Kotlin with JUnit tests, :app the app
apps/car-emulator/          cardroid-car: a head unit on the PC (SDL3, its own Material 3 UI kit)
assets/brand/               tokens.json, palettes.json, fonts (OFL), the generated mark, icon and banner
web/                        the web kit: generated tokens.css, components, gallery
site/                       cardroid.cc (Node build, no dependencies; see site/README.md)
profiles/                   car, device and key profiles (TOML, embedded at build time)
contrib/                    key build (build.sh, shim, supervisor), release build, udev rules
docs/development.md         building, testing without a car, key images, releases
MANUAL.md                   the user guide
```

Ignored, local only: `target/`, `dist/`, `local/` (tools, staged key payloads, signing key),
`backup/`, `dumps/`, `captures/`, `site/dist/`.

## Build and test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd apps/companion && ./gradlew :core:test :app:assembleDebug)
node --test site/build/check.mjs
```

Without a system SDL3 add `--no-default-features --features car-emulator/sdl-build-from-source` to
the cargo commands. Tests never need hardware or real certificates: TLS tests generate certificates,
`cardroid-fakephone` plays the phone, the flasher's and `cardroid-key`'s logic runs on `FileBackend`.
The `:core` module holds every decision the app makes, in plain Kotlin with JUnit tests; its
side-channel tests read `core/src/test/resources/side-vectors.txt`, which the agent's encoder writes
(`cargo run -p cardroid-keyagent --example side_vectors > …`; `tests/side_vectors.rs` fails when it
drifts). Accepting Android SDK licences is the user's decision, never an agent's.

## Conventions

- **Rust** stable, edition 2024. External crates are welcome when they fit; prefer pure-Rust crates
  that build without system development packages.
- **The brand.** Car Droid's look (the key's screens, the app, the flasher, the web) comes only from
  `assets/brand/tokens.json` and `palettes.json`. Never write a colour, font or radius by hand where
  a token exists, and never edit a generated file: change the tokens and run `cargo run -p
  cardroid-brand --example css|kotlin|mark|icon|android-icon` (and `cargo run -p cardroid-screens
  --example banner`); `cardroid-brand`'s tests fail when one is stale. The car emulator plays the
  car, so it keeps its own Material 3 look.
- **The website.** Copy is written in English in `site/build/pages.mjs`; each language is a table
  keyed by the English (`site/i18n/<code>.json`), so changing a sentence means translating it again.
  No em dashes or exclamation marks in shipped copy, "Android Auto" never in a headline of ours,
  only claims of what ships. Pictures are captures of the real app (emulator, no accounts or
  personal data), never mock-ups. The download page lists the latest GitHub release: never write
  checksums by hand.
- **Languages.** The app speaks English, Arabic, Chinese (Simplified), French, German, Italian,
  Japanese, Portuguese (Brazil) and Spanish. Every text it shows is a string resource in
  `app/src/main/res/values/strings_<area>.xml` (English) with its translations in
  `values-<lang>/`; the core module names what it says (`core.ui.Line`, mapped in `ui/Words.kt`)
  instead of writing English. Changing an English text means translating it again in every
  language; a new one needs all of them (lint's MissingTranslation). Arabic reads right to left:
  use start/end, never left/right, except where the car's side is meant (the rail, the driver's
  side). The debug page and the PC test hooks stay English. The website has the same languages.
- **Docs.** Keep `README.md`, `docs/development.md`, `MANUAL.md` and this file up to date when the
  architecture, the workflow or what users do changes. Each release has its section in
  `CHANGELOG.md`, in the users' words, written before the tag: the app shows it after an update.

## Platform notes

- **Windows** (`x86_64-pc-windows-gnu`, mingw-w64 with posix threads) and **macOS**
  (`aarch64`/`x86_64-apple-darwin`, osxcross) are cross-built; `contrib/release/build.sh` sets both
  up. OpenSSL and SDL3 are built from source there. On Windows nusb sends device control requests
  only through a claimed WinUSB interface (`aoa.rs`); a missing WinUSB driver is
  `UsbError::NeedsWinUsb`. Settings live in `cardroid_usb::known::config_dir`.
- **Key images off Linux** are built in memory (`memfs.rs`), proven against squashfs-tools by
  `crates/cardroid-key/tests/memfs.rs`: change both when the recipe semantics change, and run
  `cargo run -p cardroid-key --example compare_builders -- <flash.bin> <payload>` on a real backup
  before a release.
- **Vendor mode** (`apps/key-agent` `vendor`, `accessory`) is Linux only.

## The key

- The key build (`contrib/key/build.sh`) cross-compiles for `armv7-unknown-linux-musleabihf` with
  zig and `cargo-zigbuild`, OpenSSL vendored. `qemu-arm` runs the static result for smoke tests.
- On a key the agent sits behind the vendor service through `contrib/key/cardroid-shim.c`, preloaded
  into that service: its `open` of `/dev/usb_accessory` becomes a Unix socket to the agent once the
  agent answers one byte, `A`. `R`, a close, no listener or 3 s of silence make the shim open the
  real device instead, so the key falls back to stock. The shim runs inside a foreign process: keep
  it C and libc-only.
- Code that runs on a key must not ask the file system about a path by name (`fs::metadata`,
  `symlink_metadata`, `Path::exists`, `is_file`, `is_dir`, `canonicalize`): on the smartBox's vendor
  kernel such a `stat` from a static musl binary fails with `EINVAL`, while `open`, `read`, sockets
  and `chmod` work. Open the file instead, as `vendor::bind` does. qemu-user does not show this.
- **The relay.** On a key (`relay = true`) every message of the phone's session crosses to the car
  unchanged and back, and the key sends the car nothing of its own; full screen replaces only the
  video data on the car's video channel (`splice.rs`). The car's stream stays started meanwhile:
  the phone's stop and start (its answers to the focus full screen takes and gives back) stay on
  the key, and while the car shows its own screen (a reverse camera) the key sends no pictures and
  stops and starts the stream as a phone does; a radio that comes back to a stopped stream may
  show a notice of its own instead of the picture. Keep it that way: the closer the car's link is
  to the stock adapter's, the less a strict head unit can object to.
  `contrib/key/compare-links.py` checks both links match; the desk car warns about video on a
  stopped stream.
- **One Android Auto frame per USB transfer toward the car.** A phone writes each frame on its own
  and splits large messages at 16120 bytes (`frame::MAX_FRAGMENT`); some head units read one frame
  per transfer and drop Android Auto when frames are glued or cut. The accessory writer
  (`apps/key-agent/src/accessory.rs`) cuts the agent's bytes back into frames and writes each alone.
  The car emulator audits every transfer (`--strict-usb` hangs up like a strict radio).
- **TLS.** The head-unit side runs on OpenSSL (`tls_openssl.rs`): wireless keys accept only
  plain-RSA key exchange, which rustls does not implement; keep the ClientHello car-like (TLS 1.2,
  no SNI). The phone side runs on rustls; real certificates are X.509 v1, so never parse them with
  webpki there (`tls.rs`). `cargo run -p cardroid-usb --example tls_bridge` puts any TLS client in
  front of a device's handshake.
- The side channel has a keep-alive: the app sends something at least every 2 s and the agent drops
  a silent one after 5 s; limits live in `driver::Timing`, which tests shorten. Both ends skip a
  message type they do not know, so a new message must not break the other side's older version:
  the key sends one only to an app that asked (`AreaRequest` → `VideoArea`, the part of the video
  the car shows, its margins left out).
- **Input in full screen.** The car's touches go to the app in the video's pixels, inside the part
  the car shows (`car::visible_area`, `touch_to_area`); its keys go to the app too (Back to the app
  in front, the media keys to the phone's player), except the voice and phone buttons, which
  Android Auto keeps as the car's own (`relay::ANDROID_AUTO_KEYS`).
- Wireless keys enumerate as a phone and wait for a car to start the accessory handshake; many
  re-enumerate in a loop when nobody does. Plugging a key into a PC that plays a head unit can make it
  overwrite what it cached from the last car: back it up first (rule 6).

## The Android app on a phone

- **Builds.** `assembleDebug` for development, `assembleStaging` for release speed with the PC test
  hooks, `assembleRelease` with the upload key and no hooks. Any `adb install` makes Car Droid
  vanish from Android Auto's apps: run the app's "Show Car Droid in Android Auto" again afterwards.
- **The helper** runs with the shell's rights and dies with adbd, which every USB role change
  restarts; the app starts a new one by itself, through adb's TCP mode on 127.0.0.1:5555 or wireless
  debugging. By hand: `adb shell "CLASSPATH=$(adb shell pm path app.cardroid | cut -d: -f2) nohup
  app_process / app.cardroid.helper.HelperMain >/dev/null 2>&1 &"`. Its starts are logged in
  `/data/local/tmp/cardroid-helper.log`.
- **Portrait-only apps** fill their place on the car (`core/shell/AppShape.kt`): from Android 16 the
  display itself ignores apps' shapes, where the phone has that call switched on; on 14 and 15 the
  helper turns on Android's compatibility changes for the app while its display exists and off
  again after. Android keeps those over a restart, so the apps are listed in
  `/data/local/tmp/cardroid-filled-apps` for the next helper to clean up. Each version takes another
  way: after a change there, try an emulator of each (14, 15, 16 and newer).
- **Test hooks** (debug and staging builds, shell user only): `adb shell am broadcast -n
  app.cardroid/.stream.DevControlReceiver -a app.cardroid.dev.<ACTION>` with MIRROR,
  BACK_TO_ANDROID_AUTO, OPEN (`--es pkg <package>`), SPLIT, FLOAT, HOME, BACK, FULLSCREEN, PAIR,
  PAIR_CODE, START_HELPER, ANDROID_AUTO_MAP, PERFORMANCE, INSIDE_ANDROID_AUTO, ANDROID_AUTO_TAP,
  ANDROID_AUTO_WIDTH, DEBUG_LOG and KEY_LOG.
- **The car shell without a car**: `adb shell am start -n app.cardroid/.demo.CarDemoActivity --ei
  width 1280 --ei height 720 --ei dpi 160` draws the real car shell on the phone's screen (needs the
  helper). The website's captures are made this way on the emulator. `--ez insideAndroidAuto true`
  makes it the shell Android Auto shows (the compact rail); started again with `-f 0x20000000
  --ei area <width>` it narrows Car Droid's area as Android Auto's own split does (and back).
  `--ez androidAutoGestures true` with it passes the screen's touches on as Android Auto does:
  taps, scrolls and flings, a drag without the point it started from (`SurfaceGestures`); `--ei
  dpi 288` at 1280x720 gives it Android Auto's own density (400 dp on the short side).
- **A language**: `adb shell cmd locale set-app-locales app.cardroid --locales ar` (any of the app's
  languages, `en-US` back), then restart the app and the helper. Arabic is the one to try after a
  layout change: the car screen's frame stays as the car has it, the launcher reads right to left.
- **The debug page**: ten quick taps on the version at the bottom of the app, then ⋮. It shows the
  app's state and live logs of the app and of the key.
- **Streaming services** open in Chrome's engine as custom tabs on their own display: their players
  need Widevine with protected decoding, which WebView does not offer. Services that refuse a
  phone's browser are marked REFUSED and not offered; never try to get past a service's copy
  protection. The list is `core/src/main/resources/streaming-sites.tsv` (the website reads it too).
- Filter the phone's log to the app's tags: `cardroid-car-display`, `cardroid-car-shell`,
  `cardroid-privileged`, `cardroid-helper`, `cardroid-wireless`, `cardroid-key-log`.
