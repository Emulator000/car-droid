# Developing Car Droid

How to build every part, test without a car, and build and flash a key. For the project's rules and
conventions, read [AGENTS.md](../AGENTS.md); for using Car Droid, [MANUAL.md](../MANUAL.md).

## The Rust workspace

```sh
cargo build --release                 # every program into target/release/
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Needs SDL3 and OpenSSL 3 found through `pkg-config` (your distribution's development packages, or
Homebrew's with `PKG_CONFIG_PATH` and `OPENSSL_DIR` pointing at them). Without a system SDL3, add
`--no-default-features --features car-emulator/sdl-build-from-source` (needs CMake). The tests need
squashfs-tools (`mksquashfs`, `unsquashfs`) on `PATH` and a C compiler for the preload shim's tests;
they never need hardware or real certificates.

### Windows and macOS

The desktop programs cross-build from Linux: Windows (`x86_64-pc-windows-gnu`) with mingw-w64 (posix
threads), macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`) with
[osxcross](https://github.com/tpoechtrager/osxcross). OpenSSL and SDL3 are built from source and
linked in, and the flasher builds a key's image in memory instead of running squashfs-tools.
`contrib/release/build.sh windows-x86_64|macos-arm64|macos-x86_64` does it all; by hand on Windows:

```sh
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C link-arg=-static" \
  cargo build --release --target x86_64-pc-windows-gnu -p flasher -p car-emulator -p key-tool \
  -p key-agent -p mirror-standin --no-default-features --features car-emulator/sdl-build-from-source-static
```

The car emulator, `cardroid-key` and the mirror stand-in need mingw's `libstdc++-6.dll`,
`libgcc_s_seh-1.dll` and `libwinpthread-1.dll` beside them. On Windows a key in recovery mode and a
device in accessory mode need Microsoft's WinUSB driver, installed once with
[Zadig](https://zadig.akeo.ie); the tools say so when it is missing. macOS needs no driver.

### The Android app

`apps/companion/` (Kotlin, Gradle, JDK 21, the Android SDK): `./gradlew :core:test :app:assembleDebug`.
See [its README](../apps/companion/README.md).

### The key

The key agent builds for the key as one static 32-bit ARM binary (musl, OpenSSL compiled in),
cross-compiled with zig:

```sh
rustup target add armv7-unknown-linux-musleabihf
cargo install cargo-zigbuild          # and zig, and a Perl with FindBin for OpenSSL's build
contrib/key/build.sh                  # target/key/cardroid-key-agent and cardroid-shim.so
```

## USB permissions (Linux)

```sh
sudo cp contrib/udev/70-android-accessory.rules contrib/udev/71-allwinner-fel.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules
```

The first rule covers Android accessory mode (`18d1:2d00`–`2d05`), the second an Allwinner key in
recovery (FEL) mode.

## Certificates

Android Auto encrypts every session, and a phone talks only to head units that present a
certificate signed for Android Auto. This repository ships none. The car emulator and the desk agent
read a head-unit pair in PEM format from `$XDG_CONFIG_HOME/cardroid/certs/hu_cert.pem` and
`hu_key.pem` (or `--certs <dir>`; the settings folder is `%APPDATA%\cardroid` on Windows and
`~/Library/Application Support/cardroid` on macOS). A key uses its own.

## Testing without a car

`cardroid-car` plays a head unit on the PC, over USB (a phone on a cable, or a key) or TCP:

```sh
./target/release/cardroid-car                          # pick a device on the start screen
./target/release/cardroid-car --car compact-800x480 --trace --capture
```

`--car` takes a built-in profile (`generic-1280x720`, `compact-800x480`, `fhd-1920x1080`) or a
TOML file like those in `profiles/cars/`; `--strict-usb`, `--link-kbps` and `--handshake-delay-ms`
behave like strict or slow radios; `--control <fifo>` takes scripted touches, keys and states
(`tap X Y`, `key CODE`, `drive on|off`, `night on|off`, `camera on|off`, `car NAME`, `fps 30|60`).
F1 opens its tools panel. It never switches an unknown device into accessory mode on its own, and
connecting a wireless key may make it overwrite what it stored about the last car: back the key up
first.

**Desk mode** runs the key's agent on the PC, between a phone on a cable and the emulator over TCP:

```sh
./target/release/cardroid-key-agent --car tcp-listen:127.0.0.1:5277 --phone usb:<path> --certs <dir>
./target/release/cardroid-car --tcp 127.0.0.1:5277
```

The agent needs a second pair in `--certs`, `md_cert.pem` and `md_key.pem`, the one it shows the
car (any self-signed RSA pair works with the emulator). Settings come from a TOML file
(`--config`; see `crates/cardroid-keyagent/src/config.rs`). The app pairs with a desk agent by a QR
code: `cardroid-key pairing-qr --token <file> --host 127.0.0.1` (with `adb reverse tcp:5289
tcp:5289`). `cardroid-mirror-standin` plays the app's side of the side channel with a test pattern.

## Keys: backups, images and flashing

**Car Droid Flasher** (`cardroid-flasher`) is the way for users: it backs the key up, builds Car
Droid from that backup and the vendor's latest update, and flashes only what changes. Underneath,
`cardroid-key` reads and rewrites the SPI NOR flash of Allwinner-based keys through the chip's FEL
recovery mode with [xfel](https://github.com/xboot/xfel) (MIT). It never writes without a verified
backup of the same chip (three identical reads, SHA-256, bound to the chip's unique id) and has no
raw write command:

```sh
./target/release/cardroid-key probe
./target/release/cardroid-key dump --label my-key          # backup/<date>-my-key/
./target/release/cardroid-key flash --backup backup/<date>-my-key --image new.bin --dry-run
./target/release/cardroid-key restore --backup backup/<date>-my-key
```

**Backups contain Bluetooth link keys and device identifiers: never share or commit them**
(`backup/` is ignored).

On a key the agent stands in front of the vendor's software: a small preload shim hands the vendor
service a socket to the agent where it expected the USB accessory device, and falls back to the real
device when the agent is not there, so the key behaves exactly as stock without it. A key image is
the vendor's own software plus Car Droid's changes, built from a verified backup and the vendor's
update package:

```sh
contrib/key/fetch-vendor-update.sh smartbox
contrib/key/build.sh smartbox release --backup backup/<date>-<label> \
    --vendor-update local/firmware/smartbox/<version>/update.img
```

The result is `local/key/smartbox/release.bin`, with the commands that flash it. The profile
(`profiles/keys/smartbox/`) holds the recipes: on the smartBox the image removes CarPlay to make
room, unpacks the vendor's library archive, keeps the key on Android Auto and stops the vendor's
updater (a vendor update would remove Car Droid). The `dev` variant adds a boot hook for scripts
copied to the key over MTP.

## Releases

Before tagging, write the version's section of `CHANGELOG.md`: the app shows it once after an
update (and the whole file from the debug menu), and the release notes start from it. The app
updates itself from the latest GitHub release's `release.json`; to try that, build an APK that
claims an older version with `-Pcardroid.versionName=0.1.0 -Pcardroid.versionCode=2000`.

`contrib/release/build.sh` (`all`, `desktop`, `android`, `linux-x86_64`, `windows-x86_64`,
`macos-arm64`, `macos-x86_64`) builds into `dist/`: the app (APK and App Bundle, signed with the
upload key from `contrib/release/new-upload-key.sh`, kept in `local/signing/` and never committed),
the flasher's bundle and the desk tools per system, each with `SHA256SUMS`, and `dist/release.json`
listing every file with its SHA-256. Attach the files and `release.json` to a GitHub release: the
website lists the latest release by itself (see `site/README.md`). On Linux the desk tools also need
`rustup target add x86_64-unknown-linux-musl` and the X11, Wayland, ALSA and PulseAudio development
headers, which SDL3 is compiled against. `CARDROID_VERSION=vX.Y.Z` builds a file that a release
lacks from a later commit whose programs did not change, to attach it to that release.
