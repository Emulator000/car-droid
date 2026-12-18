#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds Car Droid's release files into dist/ (ignored by git), to attach to a GitHub release or
# upload to the Play Store, and dist/release.json, the list of them the website reads.
#
# android: dist/cardroid-app-<version>/ with the app signed with the upload key
# (contrib/release/new-upload-key.sh makes it once, in local/signing/): cardroid-<version>.apk to
# hand out, cardroid-<version>.aab for the Play Store (Play App Signing), the certificate and
# SHA256SUMS. Release builds carry no debug hooks.
#
# linux-x86_64: Car Droid Flasher's bundle, as a folder and a .tar.gz:
#
#   cardroid-flasher        the flasher, for glibc 2.31 and newer (cargo-zigbuild)
#   xfel                    xboot/xfel (MIT) at a pinned commit, static (musl) with libusb (LGPL-2.1)
#                           built from source without udev, so it runs on any x86_64 Linux
#   profiles/<key>/         each supported key's key.toml and vendor.toml
#   payload/<key>/          each key's release payload (contrib/key/build.sh <key> release) without
#                           any key's own files (the flasher makes those per chip), with the
#                           profile's agent.toml
#   udev/                   the rule that gives the logged-in user the key in FEL mode
#   licences/, README.txt, SHA256SUMS
#
#   cardroid-desk-tools-<version>-linux-x86_64.tar.gz
#       cardroid-car (glibc 2.31 and newer; SDL3 and OpenSSL built from source and linked in),
#       cardroid-key, cardroid-key-agent, cardroid-mirror-standin (static, musl), xfel, udev/,
#       licences/, README.txt, SHA256SUMS
#
# windows-x86_64 (mingw-w64, cross-built; checked with Wine when it is installed):
#
#   cardroid-flasher-<version>-windows-x86_64.zip
#       cardroid-flasher.exe (no console window), xfel.exe (libusb built from source, static),
#       profiles/, payload/, licences/, README.txt (the WinUSB driver step), SHA256SUMS
#   cardroid-desk-tools-<version>-windows-x86_64.zip
#       cardroid-car.exe (SDL3 built in), cardroid-key.exe, cardroid-key-agent.exe,
#       cardroid-mirror-standin.exe, xfel.exe, the mingw C++ runtime DLLs the H.264 codec needs,
#       licences/, README.txt, SHA256SUMS
#
# macos-arm64, macos-x86_64 (osxcross, cross-built; not started by this script):
#
#   cardroid-flasher-<version>-macos-<arch>.zip
#       Car Droid Flasher.app (the flasher and xfel, profiles and payloads in its Resources),
#       licences/, README.txt, SHA256SUMS
#   cardroid-desk-tools-<version>-macos-<arch>.zip
#       Car Droid Car.app (cardroid-car), cardroid-key, cardroid-key-agent, cardroid-mirror-standin,
#       xfel, licences/, README.txt, SHA256SUMS
#   The apps are signed ad hoc when rcodesign (apple-codesign) is found ($RCODESIGN, PATH or
#   local/tools/rcodesign/bin/); without it only the linker's ad hoc signature of each program
#   is there (enough to run on Apple silicon, not a signed bundle).
#
# Usage: contrib/release/build.sh [all|desktop|android|linux-x86_64|windows-x86_64|macos-arm64|
#                                  macos-x86_64]
# (all by default: android and every desktop target; desktop: the four desktop targets)
#
# Needs: Linux: zig and cargo-zigbuild. Windows: x86_64-w64-mingw32-gcc and -windres, cmake, perl,
# the Rust target x86_64-pc-windows-gnu. macOS: osxcross ($OSXCROSS: its target/ folder, with
# bin/ and SDK/; or its bin/ on PATH), cmake, perl, the Rust targets aarch64-apple-darwin and
# x86_64-apple-darwin. The key payloads need contrib/key/build.sh, which needs zig: without zig,
# CARDROID_PAYLOAD_DIR=<dir> takes payloads staged earlier (<dir>/<key>/recipe.toml, or
# <dir>/<key>/release/ as local/key/ holds them), else those already in local/key/<key>/release/,
# else the bundles go out without payloads, with a loud warning.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
target=${1:-all}
case "$target" in
all) targets="android linux-x86_64 windows-x86_64 macos-arm64 macos-x86_64" ;;
desktop) targets="linux-x86_64 windows-x86_64 macos-arm64 macos-x86_64" ;;
android | linux-x86_64 | windows-x86_64 | macos-arm64 | macos-x86_64) targets=$target ;;
*)
    echo "unknown target '$target': all, desktop, android, linux-x86_64, windows-x86_64," \
        "macos-arm64 or macos-x86_64" >&2
    exit 2
    ;;
esac

fail() {
    echo "release: $*" >&2
    exit 1
}

warn() {
    printf '\n*** release: WARNING: %s ***\n\n' "$*" >&2
}

need() {
    command -v "$1" >/dev/null 2>&1 || fail "$1 is missing: $2"
}

# CARDROID_VERSION names the version instead of git: for a file added later to an existing release
# (a platform it lacked), built from a commit whose programs are the release's own.
version=${CARDROID_VERSION:-$(git describe --tags --always --dirty)}
work="local/release-build"

# The release files are public, so this machine's paths stay out of them: Rust's panic messages
# carry source paths, and the vendored OpenSSL keeps its build folder (its default configuration
# folders) and its compiler's command line. So the release build has folders of its own outside
# the home folder: cargo's output, cargo's home (the crates' sources) and the caches (cargo-zigbuild's
# compiler wrappers, zig's); and Rust maps what is left, the repository and the toolchain, to neutral
# names (cargo takes one source of flags per target).
neutral=${CARDROID_RELEASE_HOME:-/var/tmp/car-droid-release}
tdir="$neutral/target"
CARGO_TARGET_DIR=$tdir
CARGO_HOME="$neutral/cargo"
XDG_CACHE_HOME="$neutral/cache"
ZIG_GLOBAL_CACHE_DIR="$neutral/cache/zig"
export CARGO_TARGET_DIR CARGO_HOME XDG_CACHE_HOME ZIG_GLOBAL_CACHE_DIR
rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
remap="--remap-path-prefix=$root=/car-droid --remap-path-prefix=$rustup_home=/rustup --remap-path-prefix=$neutral=/build"
for t in X86_64_UNKNOWN_LINUX_GNU X86_64_UNKNOWN_LINUX_MUSL X86_64_PC_WINDOWS_GNU AARCH64_APPLE_DARWIN X86_64_APPLE_DARWIN ARMV7_UNKNOWN_LINUX_MUSLEABIHF; do
    eval "CARGO_TARGET_${t}_RUSTFLAGS=\"\${CARGO_TARGET_${t}_RUSTFLAGS:-} \$remap\""
    export "CARGO_TARGET_${t}_RUSTFLAGS"
done
mkdir -p dist "$work/src"

# zig and cargo-zigbuild downloaded into local/tools/ (no system install needed) count as found.
for d in "$root/local/tools/zig" "$root/local/tools/cargo-zigbuild/bin"; do
    [ -d "$d" ] && PATH="$d:$PATH"
done
export PATH

# ---------------------------------------------------------------------------------------------
# dist/release.json: every file built for this version, merged across runs (dist/release-files.tsv
# keeps the list: name, kind, os, arch, size, sha256).

ledger=dist/release-files.tsv
if [ ! -f "$ledger" ] || [ "$(head -n 1 "$ledger")" != "version $version" ]; then
    echo "version $version" >"$ledger"
fi

# record <kind> <os> <arch> <file>: lists a release file in dist/release.json.
record() {
    rec_name=$(basename "$4")
    rec_size=$(wc -c <"$4" | tr -d ' ')
    rec_sum=$(sha256sum "$4" | cut -d' ' -f1)
    grep -v "^$rec_name	" "$ledger" >"$ledger.new" || true
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$rec_name" "$1" "$2" "$3" "$rec_size" "$rec_sum" >>"$ledger.new"
    mv "$ledger.new" "$ledger"
}

write_manifest() {
    # The APK's signing certificate (SHA-256), as apksigner read it from the APK: the website shows it.
    cert=$(sed -n 's/^Signer #1 certificate SHA-256 digest: *//p' "dist/cardroid-app-$version/signing-certificate.txt" 2>/dev/null || true)
    awk -F'\t' -v version="$version" -v date="$(date -u +%F)" -v cert="$cert" '
        NR == 1 { next }
        { files[n++] = sprintf("{\"name\":\"%s\",\"kind\":\"%s\",\"os\":\"%s\",\"arch\":\"%s\",\"size\":%s,\"sha256\":\"%s\"}", $1, $2, $3, $4, $5, $6) }
        END {
            printf "{\"version\":\"%s\",\"date\":\"%s\",\"repo\":\"Emulator000/car-droid\",", version, date
            if (cert != "") printf "\"apkCertSha256\":\"%s\",", cert
            printf "\n \"files\":["
            for (i = 0; i < n; i++) printf "%s%s", (i ? ",\n  " : "\n  "), files[i]
            printf "]}\n"
        }' "$ledger" >dist/release.json
    echo "wrote dist/release.json ($(($(wc -l <"$ledger") - 1)) files)"
}

# ---------------------------------------------------------------------------------------------
# Android

build_android() {
    out="dist/cardroid-app-$version"
    if [ -z "${CARDROID_SIGNING:-}" ] && [ ! -f local/signing/keystore.properties ]; then
        fail "no upload key: run contrib/release/new-upload-key.sh once"
    fi
    # Without JAVA_HOME, Homebrew's JDK 21 when there is one; else Gradle finds java on PATH.
    if [ -z "${JAVA_HOME:-}" ] && command -v brew >/dev/null 2>&1 &&
        [ -d "$(brew --prefix)/opt/openjdk@21" ]; then
        JAVA_HOME="$(brew --prefix)/opt/openjdk@21"
        export JAVA_HOME
    fi
    # The bundle for the Play Store leaves out the navigation car app (Car Droid inside Android
    # Auto), which Google's review would not accept; the APK carries it.
    (cd apps/companion && ./gradlew -q :core:test :app:assembleRelease && ./gradlew -q :app:bundleRelease -PplayStore)
    rm -rf "$out"
    mkdir -p "$out"
    cp apps/companion/app/build/outputs/apk/release/app-release.apk "$out/cardroid-$version.apk"
    cp apps/companion/app/build/outputs/bundle/release/app-release.aab "$out/cardroid-$version.aab"
    sdk=$(sed -n 's/^sdk.dir=//p' apps/companion/local.properties)
    apksigner=$(ls "$sdk"/build-tools/*/apksigner 2>/dev/null | sort | tail -n 1)
    [ -n "$apksigner" ] || fail "apksigner not found in $sdk/build-tools"
    "$apksigner" verify --print-certs "$out/cardroid-$version.apk" >"$out/signing-certificate.txt" ||
        fail "the APK's signature does not verify"
    (cd "$out" && sha256sum ./*.apk ./*.aab >SHA256SUMS)
    record app android universal "$out/cardroid-$version.apk"
    echo "built $out/ (apk, aab, certificate, sums)"
}

# ---------------------------------------------------------------------------------------------
# What every flasher bundle shares: xfel and libusb from pinned sources, the profiles, the payloads.

libusb_version=1.0.29
libusb_sha256=5977fc950f8d1395ccea9bd48c06b3f808fd3c2c961b44b0c2e6e29fc3a70a85
xfel_commit=7ad232c
xfel_src="local/tools/xfel"
tarball="$work/src/libusb-$libusb_version.tar.bz2"

fetch_sources() {
    if [ ! -f "$tarball" ]; then
        curl -fsSL --max-time 300 -o "$tarball.part" \
            "https://github.com/libusb/libusb/releases/download/v$libusb_version/libusb-$libusb_version.tar.bz2"
        mv "$tarball.part" "$tarball"
    fi
    echo "$libusb_sha256  $tarball" | sha256sum -c --quiet - ||
        fail "libusb $libusb_version does not match its pinned SHA-256"
    [ -d "$xfel_src" ] || git clone -q https://github.com/xboot/xfel "$xfel_src"
    [ "$(git -C "$xfel_src" rev-parse --short=7 HEAD)" = "$xfel_commit" ] ||
        fail "$xfel_src is not at the pinned commit $xfel_commit"
}

# libusb_build <name> <configure arguments...>: a static libusb in $root/$work/libusb-<name>,
# built once from the checked tarball. Prints nothing; sets libusb_out.
libusb_build() {
    lu_name=$1
    shift
    libusb_out="$root/$work/libusb-$lu_name"
    [ -f "$libusb_out/lib/libusb-1.0.a" ] && return 0
    lu_src="$work/libusb-$libusb_version-$lu_name"
    rm -rf "$lu_src"
    mkdir -p "$lu_src"
    tar -xjf "$tarball" -C "$lu_src"
    (
        cd "$lu_src/libusb-$libusb_version"
        "$@" --enable-static --disable-shared --prefix="$libusb_out" >/dev/null
        make -s -j"$(nproc)" >/dev/null
        make -s install >/dev/null
    )
}

# Each key's payload, staged once per run into $work/payload/<key>/, without any key's own files.
payloads_staged=""
stage_payloads() {
    [ -n "$payloads_staged" ] && return 0
    rm -rf "$work/payload"
    mkdir -p "$work/payload"
    have_zig=""
    command -v zig >/dev/null 2>&1 && command -v cargo-zigbuild >/dev/null 2>&1 && have_zig=1
    for key in profiles/keys/*/; do
        id=$(basename "$key")
        [ -f "$key/key.toml" ] || continue
        from=""
        if [ -n "${CARDROID_PAYLOAD_DIR:-}" ]; then
            for d in "$CARDROID_PAYLOAD_DIR/$id" "$CARDROID_PAYLOAD_DIR/$id/release"; do
                [ -f "$d/recipe.toml" ] && from=$d
            done
            [ -n "$from" ] || warn "CARDROID_PAYLOAD_DIR has no payload for $id"
        elif [ -n "$have_zig" ]; then
            contrib/key/build.sh "$id" release >/dev/null
            from="local/key/$id/release"
        elif [ -f "local/key/$id/release/recipe.toml" ]; then
            warn "zig is missing: $id's payload is the one staged earlier in local/key/$id/release/," \
                "which may be older than this source. Rebuild it with contrib/key/build.sh $id release" \
                "where zig is installed, or pass CARDROID_PAYLOAD_DIR"
            from="local/key/$id/release"
        fi
        if [ -z "$from" ]; then
            warn "NO PAYLOAD FOR $id: zig is missing and nothing was staged. The bundles go out" \
                "without it and their flasher says the key's Car Droid files are missing." \
                "Install zig and cargo-zigbuild, or pass CARDROID_PAYLOAD_DIR"
            continue
        fi
        cp -R "$from" "$work/payload/$id"
        rm -f "$work/payload/$id/pairing.token" "$work/payload/$id/hu_cert.pem" "$work/payload/$id/hu_key.pem"
        # The settings everyone gets are the profile's: a key's own copy in local/key/ carries its
        # owner's edits and notes.
        if [ -f "$work/payload/$id/agent.toml" ] && [ -f "$key/agent.toml" ]; then
            cp "$key/agent.toml" "$work/payload/$id/agent.toml"
        fi
    done
    payloads_staged=1
}

# profiles_and_payloads <dir>: profiles/<key>/ and payload/<key>/ into <dir>.
profiles_and_payloads() {
    mkdir -p "$1/profiles" "$1/payload"
    for key in profiles/keys/*/; do
        id=$(basename "$key")
        [ -f "$key/key.toml" ] || continue
        mkdir -p "$1/profiles/$id"
        cp "$key/key.toml" "$1/profiles/$id/"
        [ -f "$key/vendor.toml" ] && cp "$key/vendor.toml" "$1/profiles/$id/"
        [ -d "$work/payload/$id" ] && cp -R "$work/payload/$id" "$1/payload/$id"
    done
    return 0
}

no_key_files() {
    if find "$1" -name pairing.token -o -name hu_key.pem -o -name hu_cert.pem | grep -q .; then
        fail "a key's own file is in $1"
    fi
}

# flasher_licences <dir>: Car Droid, xfel, libusb and the flasher's fonts.
flasher_licences() {
    mkdir -p "$1"
    cp LICENSE "$1/Car-Droid-GPL-3.0-or-later.txt"
    cp "$xfel_src/LICENSE" "$1/xfel-MIT.txt"
    tar -xjf "$tarball" -O "libusb-$libusb_version/COPYING" >"$1/libusb-LGPL-2.1-or-later.txt"
    for f in assets/brand/fonts/OFL-*.txt; do
        cp "$f" "$1/$(basename "$f" .txt | sed 's/^OFL-//')-OFL-1.1.txt"
    done
}

# crate_file <crate> <path in the crate>: a file of a crate this build used, from cargo's sources.
crate_file() {
    v=$(awk -v n="$1" '$0 == "name = \"" n "\"" { getline; gsub(/version = |"/, ""); print; exit }' Cargo.lock)
    for d in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$1-$v"; do
        [ -f "$d/$2" ] && { echo "$d/$2"; return 0; }
    done
    fail "cannot find $1 $v's $2 in cargo's sources (run cargo fetch)"
}

# tools_licences <dir>: what the desk tools carry besides the flasher's: SDL3, OpenSSL, OpenH264,
# the car emulator's fonts and icons.
tools_licences() {
    flasher_licences "$1"
    cp "$(crate_file sdl3-src SDL/LICENSE.txt)" "$1/SDL3-zlib.txt"
    cp "$(crate_file openssl-src openssl/LICENSE.txt)" "$1/OpenSSL-Apache-2.0.txt"
    cp "$(crate_file openh264-sys2 upstream/LICENSE)" "$1/OpenH264-BSD-2-Clause.txt"
    cp apps/car-emulator/assets/fonts/OFL.txt "$1/GoogleSans-OFL-1.1.txt"
    cp apps/car-emulator/assets/icons/LICENSE "$1/MaterialSymbols-Apache-2.0.txt"
}

sums() {
    (cd "$1" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum >SHA256SUMS)
}

# zip_up <folder in dist>: dist/<folder>.zip, symlinks kept, no extra attributes.
zip_up() {
    rm -f "dist/$1.zip"
    (cd dist && zip -q -r -y -X "$1.zip" "$1")
}

# ---------------------------------------------------------------------------------------------
# Linux

build_linux() {
name="cardroid-flasher-$version-linux-x86_64"
out="dist/$name"
rm -rf "$out"
mkdir -p "$out"
fetch_sources

# 1. The flasher.
cargo zigbuild --release -p flasher --bin cardroid-flasher --target x86_64-unknown-linux-gnu.2.31
cp "$tdir/x86_64-unknown-linux-gnu/release/cardroid-flasher" "$out/"

# 2. xfel, static, with libusb from source (pinned, checked): for this bundle and the desk tools.
libusb_build musl env CC="zig cc -target x86_64-linux-musl" ./configure --host=x86_64-linux-musl --disable-udev
mkdir -p "$work/linux"
# shellcheck disable=SC2046
zig cc -target x86_64-linux-musl -O2 -s -static -I "$xfel_src" -I "$libusb_out/include/libusb-1.0" \
    $(ls "$xfel_src"/*.c "$xfel_src"/chips/*.c) "$libusb_out/lib/libusb-1.0.a" -o "$work/linux/xfel"
cp "$work/linux/xfel" "$out/"

# 3. Profiles and payloads, without any key's own files.
stage_payloads
profiles_and_payloads "$out"
no_key_files "$out"

# 4. udev rule, licences, README, sums.
mkdir -p "$out/udev"
cp contrib/udev/71-allwinner-fel.rules "$out/udev/"
flasher_licences "$out/licences"
cat >"$out/README.txt" <<TXT
Car Droid Flasher $version (linux-x86_64)

Turns a supported wireless Android Auto key into a Car Droid key: it backs the key up, builds
Car Droid from that backup and the vendor's own update (downloaded from the vendor), and writes
only what changes. Any backup can be written back.

1. Once, give your user the key in recovery mode:
     sudo cp udev/71-allwinner-fel.rules /etc/udev/rules.d/
     sudo udevadm control --reload
2. Run ./cardroid-flasher and follow it.

Backups, firmware and each key's own files stay in ~/CarDroid/. xfel is xboot/xfel (MIT) at
commit $xfel_commit, linked statically with libusb $libusb_version (LGPL-2.1-or-later), both
unmodified and rebuilt from source by contrib/release/build.sh in Car Droid's repository.
Licences: licences/.
TXT
sums "$out"
tar -czf "dist/$name.tar.gz" -C dist "$name"
record flasher linux x86_64 "dist/$name.tar.gz"
echo "built dist/$name/ and dist/$name.tar.gz"

build_linux_tools
}

# The desk tools for Linux. The command line programs are static (musl), with OpenSSL from source,
# and run on any x86_64 Linux. They are not built for glibc like the car: the key agent's build
# script compiles the H.264 codec for this machine, and a build for this machine's own platform
# would hand that step zig's compiler, whose C++ library this machine's linker lacks.
# The car is built for glibc 2.31 and newer, so that SDL3 can load the system's X11 or Wayland and
# sound libraries when it starts; SDL3 and OpenSSL are built from source and linked in. SDL3 is
# compiled against this machine's headers of those libraries, found after zig's own C library
# headers so the glibc stays 2.31; CMake, which does not learn the multiarch library folder from
# zig, is told where the libraries are, since SDL3 takes the names it loads from them.
build_linux_tools() {
    need cmake "SDL3 is built from source with CMake"
    need perl "OpenSSL is built from source with Perl"
    need wayland-scanner "SDL3's Wayland support needs wayland-scanner (libwayland-bin)"
    [ -f /usr/include/X11/Xlib.h ] || fail "SDL3 needs the X11 headers (libx11-dev, libxext-dev)"
    [ -f /usr/include/wayland-client.h ] || fail "SDL3 needs the Wayland headers (libwayland-dev)"
    rustup target list --installed | grep -qx x86_64-unknown-linux-musl ||
        fail "rustup target add x86_64-unknown-linux-musl"
    CARGO_PROFILE_RELEASE_STRIP=symbols \
        cargo zigbuild --release --target x86_64-unknown-linux-musl -p key-tool -p key-agent -p mirror-standin
    multiarch=/usr/lib/x86_64-linux-gnu
    CFLAGS_x86_64_unknown_linux_gnu="-idirafter /usr/include -idirafter /usr/include/x86_64-linux-gnu" \
        CMAKE_LIBRARY_PATH="$multiarch" CARGO_PROFILE_RELEASE_STRIP=symbols \
        cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.31 -p car-emulator --no-default-features \
        --features sdl-build-from-source-static,openssl-vendored

    name="cardroid-desk-tools-$version-linux-x86_64"
    out="dist/$name"
    rm -rf "$out"
    mkdir -p "$out/udev"
    cp "$tdir/x86_64-unknown-linux-gnu/release/cardroid-car" "$out/"
    for p in cardroid-key cardroid-key-agent cardroid-mirror-standin; do
        cp "$tdir/x86_64-unknown-linux-musl/release/$p" "$out/"
    done
    for p in cardroid-car cardroid-key cardroid-key-agent cardroid-mirror-standin; do
        "$out/$p" --help >/dev/null || fail "$p --help fails"
    done
    for lib in libX11.so.6 libwayland-client.so.0 libasound.so.2 libpulse.so.0; do
        grep -q -a -F "$lib" "$out/cardroid-car" || fail "SDL3 was built without $lib (its -dev package?)"
    done
    cp "$work/linux/xfel" "$out/"
    cp contrib/udev/70-android-accessory.rules contrib/udev/71-allwinner-fel.rules "$out/udev/"
    tools_licences "$out/licences"
    cat >"$out/README.txt" <<TXT
Car Droid desk tools $version (linux-x86_64; the car needs glibc 2.31 or newer)

The programs for trying Car Droid on a PC, from a terminal:

  cardroid-car                 the car: an Android Auto head unit in a window (X11 or Wayland)
  cardroid-key-agent           the key's relay on this PC (desk mode)
  cardroid-mirror-standin      plays the phone app's side channel with a test pattern
  cardroid-key                 backs up, inspects and reflashes keys (with xfel beside it)

Each one has --help. To reach a phone in accessory mode or a key in recovery mode over USB, once:
  sudo cp udev/*.rules /etc/udev/rules.d/
  sudo udevadm control --reload
docs/development.md in Car Droid's repository describes them; settings and certificates live in
~/.config/cardroid/. The command line programs are static and run on any x86_64 Linux. The car
has SDL3 and OpenSSL built in and loads the system's X11 or Wayland and sound libraries when it
starts. Licences: licences/.
TXT
    sums "$out"
    tar -czf "dist/$name.tar.gz" -C dist "$name"
    record tools linux x86_64 "dist/$name.tar.gz"
    echo "built dist/$name/ and dist/$name.tar.gz"
}

# ---------------------------------------------------------------------------------------------
# Windows

# The README.txt part every Windows bundle shares: the one driver step.
windows_driver_note() {
    cat <<'TXT'
The WinUSB driver (once per device kind)

Windows talks to a key in recovery mode, and to a phone or key in Android Auto's accessory
mode, only through Microsoft's own WinUSB driver, which it does not install by itself for them.
Zadig (https://zadig.akeo.ie, free) installs it in a minute:

  1. Put the key in recovery mode and plug it in (the flasher shows how).
  2. Run Zadig. Choose Options > List All Devices.
  3. Pick the device whose USB ID is 1F3A EFE8 (it may be named "Unknown Device" or after the
     chip). Check the USB ID: never replace the driver of your keyboard, mouse or disk.
  4. Choose WinUSB on the right and click Install Driver (or Replace Driver).
  5. Unplug the key and put it in recovery mode again.

The flasher says so when it sees a key in recovery mode that Windows has no driver for. For the
desk tools (cardroid-car, cardroid-key-agent with a phone on a cable), do the same for the phone
or key once it shows as "Android Accessory Interface" (USB ID 18D1 2D00 to 2D05), and for the
phone itself in its normal mode if switching it fails. To undo, remove the device in Device
Manager with "Delete the driver software for this device".
TXT
}

build_windows() {
    rt=x86_64-pc-windows-gnu
    need x86_64-w64-mingw32-gcc "install mingw-w64 (gcc-mingw-w64-x86-64, posix threads)"
    need x86_64-w64-mingw32-windres "install mingw-w64's binutils"
    need cmake "SDL3 is built from source with CMake"
    need perl "OpenSSL is built from source with Perl"
    need zip "the bundles are .zip files"
    rustup target list --installed | grep -qx "$rt" || fail "rustup target add $rt"
    fetch_sources

    # The programs. -static: the mingw runtime (libgcc, winpthread) goes into each .exe; only the
    # C++ runtime of the H.264 codec stays a DLL (cc links it dynamically), shipped beside.
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS:-} -C link-arg=-static"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS
    # Without their symbols the programs are less than half the size (the linker strips them).
    CARGO_PROFILE_RELEASE_STRIP=symbols \
        cargo build --release --target "$rt" -p flasher -p key-tool -p key-agent -p mirror-standin \
        -p car-emulator --no-default-features --features car-emulator/sdl-build-from-source-static
    bin="$tdir/$rt/release"

    # xfel.exe with a static libusb.
    libusb_build mingw ./configure --host=x86_64-w64-mingw32
    mkdir -p "$work/windows"
    # shellcheck disable=SC2046
    x86_64-w64-mingw32-gcc -O2 -s -static -w -I "$xfel_src" -I "$libusb_out/include/libusb-1.0" \
        $(ls "$xfel_src"/*.c "$xfel_src"/chips/*.c) "$libusb_out/lib/libusb-1.0.a" -o "$work/windows/xfel.exe"

    # The flasher.
    name="cardroid-flasher-$version-windows-x86_64"
    out="dist/$name"
    rm -rf "$out"
    mkdir -p "$out"
    cp "$bin/cardroid-flasher.exe" "$work/windows/xfel.exe" "$out/"
    stage_payloads
    profiles_and_payloads "$out"
    no_key_files "$out"
    flasher_licences "$out/licences"
    {
        cat <<TXT
Car Droid Flasher $version (windows-x86_64)

Turns a supported wireless Android Auto key into a Car Droid key: it backs the key up, builds
Car Droid from that backup and the vendor's own update (downloaded from the vendor), and writes
only what changes. Any backup can be written back.

1. Once, give Windows the WinUSB driver for the key in recovery mode (below).
2. Run cardroid-flasher.exe and follow it. Windows may warn that the program comes from an
   unknown publisher (it is not signed): choose More info, then Run anyway.

Backups, firmware and each key's own files stay in %USERPROFILE%\\CarDroid\\. xfel is xboot/xfel
(MIT) at commit $xfel_commit, linked statically with libusb $libusb_version (LGPL-2.1-or-later),
both unmodified and rebuilt from source by contrib/release/build.sh in Car Droid's repository.
Licences: licences\\.

TXT
        windows_driver_note
    } | sed 's/$/\r/' >"$out/README.txt"
    sums "$out"
    zip_up "$name"
    record flasher windows x86_64 "dist/$name.zip"
    echo "built dist/$name/ and dist/$name.zip"

    # The desk tools.
    name="cardroid-desk-tools-$version-windows-x86_64"
    out="dist/$name"
    rm -rf "$out"
    mkdir -p "$out"
    for p in cardroid-car cardroid-key cardroid-key-agent cardroid-mirror-standin; do
        cp "$bin/$p.exe" "$out/"
    done
    cp "$work/windows/xfel.exe" "$out/"
    for dll in libstdc++-6.dll libgcc_s_seh-1.dll libwinpthread-1.dll; do
        f=$(x86_64-w64-mingw32-gcc -print-file-name="$dll")
        [ -f "$f" ] || fail "$dll not found beside mingw's gcc"
        cp "$f" "$out/"
    done
    tools_licences "$out/licences"
    if [ -f /usr/share/doc/gcc-mingw-w64-base/copyright ]; then
        cp /usr/share/doc/gcc-mingw-w64-base/copyright "$out/licences/GCC-runtime-GPL-3.0-with-Runtime-Library-Exception.txt"
    fi
    if [ -f /usr/share/doc/mingw-w64-common/copyright ]; then
        cp /usr/share/doc/mingw-w64-common/copyright "$out/licences/mingw-w64-winpthreads.txt"
    fi
    {
        cat <<TXT
Car Droid desk tools $version (windows-x86_64)

The programs for trying Car Droid on a PC, from a Command Prompt or PowerShell:

  cardroid-car.exe             the car: an Android Auto head unit in a window
  cardroid-key-agent.exe       the key's relay on this PC (desk mode)
  cardroid-mirror-standin.exe  plays the phone app's side channel with a test pattern
  cardroid-key.exe             backs up, inspects and reflashes keys (with xfel.exe beside it)

Each one has --help. docs/development.md in Car Droid's repository describes them; settings and
certificates live in %APPDATA%\\cardroid\\. The DLLs beside them are mingw-w64's C++ runtime
(GCC Runtime Library Exception; winpthreads: MIT and BSD), needed by the H.264 codec.
Licences: licences\\.

TXT
        windows_driver_note
    } | sed 's/$/\r/' >"$out/README.txt"
    sums "$out"
    zip_up "$name"
    record tools windows x86_64 "dist/$name.zip"
    echo "built dist/$name/ and dist/$name.zip"

    # A first check under Wine, when it is there: every command line program answers --help.
    if command -v wine >/dev/null 2>&1; then
        WINEPREFIX="$root/$work/wine" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" \
            wineboot -i >/dev/null 2>&1 || true
        for p in cardroid-car cardroid-key cardroid-key-agent cardroid-mirror-standin xfel; do
            arg=--help
            [ "$p" = xfel ] && arg=version
            WINEPREFIX="$root/$work/wine" WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" \
                wine "$out/$p.exe" "$arg" >/dev/null 2>&1 ||
                [ "$p" = xfel ] || fail "$p.exe --help fails under Wine"
        done
        echo "checked the desk tools under Wine (--help)"
    else
        warn "Wine is missing: the Windows programs were not started once"
    fi
}

# ---------------------------------------------------------------------------------------------
# macOS

# mac_env <arch> (aarch64 or x86_64): the cross toolchain from osxcross for that Rust target.
mac_env() {
    m_arch=$1
    ox=${OSXCROSS:-}
    if [ -z "$ox" ]; then
        for d in $(echo "$PATH" | tr ':' ' '); do
            set -- "$d/$m_arch"-apple-darwin*-clang
            if [ -e "$1" ]; then
                ox=$(cd "$d/.." && pwd)
                break
            fi
        done
    fi
    [ -n "$ox" ] && [ -d "$ox/bin" ] && [ -d "$ox/SDK" ] ||
        fail "osxcross not found: set OSXCROSS to its target/ folder (with bin/ and SDK/)"
    host=$(cd "$ox/bin" && ls "$m_arch"-apple-darwin*-clang | head -n 1 | sed 's/-clang$//')
    [ -n "$host" ] || fail "osxcross has no $m_arch compiler in $ox/bin"
    sdk=$(ls -d "$ox"/SDK/MacOSX*.sdk | sort | tail -n 1)
    rt="$m_arch-apple-darwin"
    rtu=$(echo "$rt" | tr - _)
    up=$(echo "$rtu" | tr '[:lower:]' '[:upper:]')
    # clang called with --target=<arch>-apple-macosx (as cc and CMake do) looks for a linker of
    # that name: point it at osxcross's ld64.
    shims="$root/$work/osxcross-shims"
    mkdir -p "$shims"
    ld_arch=$m_arch
    [ "$m_arch" = aarch64 ] && ld_arch=arm64
    ln -sf "$ox/bin/$(echo "$host" | sed "s/^$m_arch/$ld_arch/")-ld" "$shims/$ld_arch-apple-macosx-ld"
    PATH="$shims:$ox/bin:$PATH"
    LD_LIBRARY_PATH="$ox/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    if [ "$m_arch" = aarch64 ]; then MACOSX_DEPLOYMENT_TARGET=11.0; else MACOSX_DEPLOYMENT_TARGET=10.15; fi
    export PATH LD_LIBRARY_PATH MACOSX_DEPLOYMENT_TARGET
    export "CC_$rtu=$host-clang" "CXX_$rtu=$host-clang++" "AR_$rtu=$host-ar" "RANLIB_$rtu=$host-ranlib"
    export "CARGO_TARGET_${up}_LINKER=$host-clang"
    export "CMAKE_TOOLCHAIN_FILE_$rtu=$ox/toolchain.cmake"
    OSXCROSS_HOST=$host OSXCROSS_TARGET_DIR=$ox OSXCROSS_SDK=$sdk
    OSXCROSS_TARGET=$(echo "$host" | sed 's/.*-apple-//')
    export OSXCROSS_HOST OSXCROSS_TARGET_DIR OSXCROSS_SDK OSXCROSS_TARGET
}

# info_plist <name> <id> <executable>: an app's Info.plist.
info_plist() {
    cat <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$1</string>
  <key>CFBundleName</key><string>$1</string>
  <key>CFBundleIdentifier</key><string>$2</string>
  <key>CFBundleExecutable</key><string>$3</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>$app_version</string>
  <key>CFBundleVersion</key><string>$app_version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Car Droid, GPL-3.0-or-later</string>
</dict>
</plist>
PLIST
}

# app_bundle <dir.app> <name> <id> <executable path>: an app with the Car Droid icon.
app_bundle() {
    mkdir -p "$1/Contents/MacOS" "$1/Contents/Resources"
    exe=$(basename "$4")
    cp "$4" "$1/Contents/MacOS/$exe"
    cp "$work/icons/icon.icns" "$1/Contents/Resources/icon.icns"
    info_plist "$2" "$3" "$exe" >"$1/Contents/Info.plist"
    printf 'APPL????' >"$1/Contents/PkgInfo"
}

rcodesign_bin() {
    for c in "${RCODESIGN:-}" "$(command -v rcodesign 2>/dev/null || true)" "$root/local/tools/rcodesign/bin/rcodesign"; do
        [ -n "$c" ] && [ -x "$c" ] && { echo "$c"; return 0; }
    done
    return 0
}

# sign <path>...: ad hoc signatures (apps signed as bundles, after everything is inside).
sign() {
    rc=$(rcodesign_bin)
    if [ -z "$rc" ]; then
        warn "rcodesign is missing: $(basename "$1") keeps only the linker's ad hoc signature of its" \
            "programs, not a signed app. cargo install apple-codesign --root local/tools/rcodesign"
        return 0
    fi
    for p in "$@"; do
        "$rc" sign "$p" >/dev/null 2>&1 || fail "rcodesign could not sign $p"
    done
}

build_macos() {
    arch=$1
    case "$arch" in
    arm64) cargo_arch=aarch64 ;;
    x86_64) cargo_arch=x86_64 ;;
    esac
    need cmake "SDL3 is built from source with CMake"
    need perl "OpenSSL is built from source with Perl"
    need zip "the bundles are .zip files"
    fetch_sources
    stage_payloads
    (
        mac_env "$cargo_arch"
        rustup target list --installed | grep -qx "$rt" || fail "rustup target add $rt"
        fetch_sources
        # SDL3's CMake build also links a shared SDL3 that nothing uses; it needs compiler-rt's
        # __isPlatformVersionAtLeast, which osxcross's clang lacks and Rust's std provides at the
        # program's own link. Let that unused library leave it unresolved.
        LDFLAGS="-Wl,-undefined,dynamic_lookup" \
            cargo build --release --target "$rt" -p flasher -p key-tool -p key-agent -p mirror-standin \
            -p car-emulator --no-default-features --features car-emulator/sdl-build-from-source-static
        bin="$tdir/$rt/release"
        cargo run -q -p cardroid-brand --features desktop --example desktop-icons -- "$work/icons"
        app_version=$(sed -n 's/^version = "\(.*\)"/\1/p' apps/flasher/Cargo.toml | head -n 1)

        # xfel with a static libusb (IOKit underneath).
        libusb_build "macos-$arch" env CC="$OSXCROSS_HOST-clang" AR="$OSXCROSS_HOST-ar" \
            RANLIB="$OSXCROSS_HOST-ranlib" ./configure --host="$OSXCROSS_HOST"
        mkdir -p "$work/macos-$arch"
        # shellcheck disable=SC2046
        "$OSXCROSS_HOST-clang" -O2 -w -I "$xfel_src" -I "$libusb_out/include/libusb-1.0" \
            $(ls "$xfel_src"/*.c "$xfel_src"/chips/*.c) "$libusb_out/lib/libusb-1.0.a" \
            -framework IOKit -framework CoreFoundation -framework Security -lobjc \
            -o "$work/macos-$arch/xfel"
        "$OSXCROSS_HOST-strip" "$work/macos-$arch/xfel" 2>/dev/null || true

        # The flasher, as an app: xfel beside it, the profiles and payloads in its Resources.
        name="cardroid-flasher-$version-macos-$arch"
        out="dist/$name"
        rm -rf "$out"
        mkdir -p "$out"
        app="$out/Car Droid Flasher.app"
        app_bundle "$app" "Car Droid Flasher" app.cardroid.flasher "$bin/cardroid-flasher"
        cp "$work/macos-$arch/xfel" "$app/Contents/MacOS/xfel"
        stage_payloads
        profiles_and_payloads "$app/Contents/Resources"
        no_key_files "$out"
        sign "$app"
        flasher_licences "$out/licences"
        cat >"$out/README.txt" <<TXT
Car Droid Flasher $version (macos-$arch, macOS $MACOSX_DEPLOYMENT_TARGET or newer)

Turns a supported wireless Android Auto key into a Car Droid key: it backs the key up, builds
Car Droid from that backup and the vendor's own update (downloaded from the vendor), and writes
only what changes. Any backup can be written back.

1. Move "Car Droid Flasher.app" to Applications (or anywhere).
2. Open it with a right click (or Control-click) > Open, then Open again: the app is not
   notarised by Apple, so the first start needs this once. On recent macOS, if it is refused,
   allow it in System Settings > Privacy & Security ("Open Anyway").
3. Follow it. macOS needs no driver for the key.

Backups, firmware and each key's own files stay in ~/CarDroid/. xfel (inside the app) is
xboot/xfel (MIT) at commit $xfel_commit, linked statically with libusb $libusb_version
(LGPL-2.1-or-later), both unmodified and rebuilt from source by contrib/release/build.sh in Car
Droid's repository. Licences: licences/.
TXT
        sums "$out"
        zip_up "$name"
        record flasher macos "$arch" "dist/$name.zip"
        echo "built dist/$name/ and dist/$name.zip"

        # The desk tools: the car as an app, the rest as command line programs.
        name="cardroid-desk-tools-$version-macos-$arch"
        out="dist/$name"
        rm -rf "$out"
        mkdir -p "$out"
        app_bundle "$out/Car Droid Car.app" "Car Droid Car" app.cardroid.car "$bin/cardroid-car"
        for p in cardroid-key cardroid-key-agent cardroid-mirror-standin; do
            cp "$bin/$p" "$out/"
        done
        cp "$work/macos-$arch/xfel" "$out/"
        sign "$out/Car Droid Car.app" "$out/cardroid-key" "$out/cardroid-key-agent" \
            "$out/cardroid-mirror-standin" "$out/xfel"
        tools_licences "$out/licences"
        cat >"$out/README.txt" <<TXT
Car Droid desk tools $version (macos-$arch, macOS $MACOSX_DEPLOYMENT_TARGET or newer)

The programs for trying Car Droid on a Mac:

  Car Droid Car.app            the car: an Android Auto head unit in a window (its program,
                               with options: Car Droid Car.app/Contents/MacOS/cardroid-car)
  cardroid-key-agent           the key's relay on this Mac (desk mode)
  cardroid-mirror-standin      plays the phone app's side channel with a test pattern
  cardroid-key                 backs up, inspects and reflashes keys (with xfel beside it)

Each one has --help. They are not notarised: open the app once with a right click > Open, and
clear the download mark of the command line programs once in Terminal:
  xattr -d com.apple.quarantine cardroid-key cardroid-key-agent cardroid-mirror-standin xfel
docs/development.md in Car Droid's repository describes them; settings and certificates live in
~/Library/Application Support/cardroid/. Licences: licences/.
TXT
        sums "$out"
        zip_up "$name"
        record tools macos "$arch" "dist/$name.zip"
        echo "built dist/$name/ and dist/$name.zip"
    )
}

# ---------------------------------------------------------------------------------------------

for t in $targets; do
    case "$t" in
    android) build_android ;;
    linux-x86_64) build_linux ;;
    windows-x86_64) build_windows ;;
    macos-arm64) build_macos arm64 ;;
    macos-x86_64) build_macos x86_64 ;;
    esac
done
write_manifest
