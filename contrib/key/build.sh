#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds what runs on a wireless key: cardroid-key-agent for 32-bit ARM with musl, static, with
# OpenSSL compiled in, and cardroid-shim.so, the preload shim for the vendor service, linked
# against the key's own musl. The results land in target/key/.
#
# Usage: contrib/key/build.sh [<profile> <release|dev|measure>
#                              [--backup <dir> [--vendor-update <update.img>]]]
#
# With a profile (a directory of profiles/keys/) and a variant it then stages an image's
# payload: local/key/<profile>/<variant>/ is refilled from scratch with the profile's
# recipe-<variant>.toml as recipe.toml and every file that recipe puts, looked up in this
# order: local/key/<profile>/ (this key's own files), profiles/keys/<profile>/, contrib/key/,
# target/key/. This key's own files are created once, when missing, and then kept:
# pairing.token (32 random bytes, mode 0600), hu_cert.pem/hu_key.pem (the head-unit pair
# toward the vendor service, which never checks it) and agent.toml (copied from the profile;
# edit this copy, it goes into every image you stage). When the recipe puts brand/ files,
# `cardroid-key brand` renders them from the profile's brand.toml, whose title also goes on the
# agent's own screens (CARDROID_BRAND_TITLE for the agent's build).
#
# With --backup (a verified backup of the key, from `cardroid-key dump`) it then builds the whole
# image, local/key/<profile>/<variant>.bin, with `cardroid-key image`: the backup's flash, the
# vendor's update package written over it when --vendor-update is given (its parts go where the
# profile's vendor.toml says; contrib/key/fetch-vendor-update.sh downloads the latest), then the
# staged recipe. The recipes are written for the vendor version in vendor.toml: without
# --vendor-update the key must already run it.
#
# Needs zig, cargo-zigbuild and the Rust target armv7-unknown-linux-musleabihf (see
# docs/development.md, "The key"), and openssl to create the head-unit pair.
set -eu

TARGET=armv7-unknown-linux-musleabihf
root=$(cd "$(dirname "$0")/../.." && pwd)
out="$root/target/key"
# Cargo's own output folder: target/, unless CARGO_TARGET_DIR moves it (the release build does).
cargo_out=${CARGO_TARGET_DIR:-$root/target}

fail() {
    echo "build.sh: $*" >&2
    exit 1
}

usage="usage: build.sh [<profile> <release|dev|measure> [--backup <dir> [--vendor-update <update.img>]]]"
profile=${1:-}
variant=${2:-}
backup=""
vendor_update=""
if [ $# -gt 2 ]; then
    shift 2
    while [ $# -gt 0 ]; do
        case "$1" in
        --backup) [ $# -ge 2 ] || fail "$usage"; backup=$2; shift 2 ;;
        --vendor-update) [ $# -ge 2 ] || fail "$usage"; vendor_update=$2; shift 2 ;;
        *) fail "$usage" ;;
        esac
    done
fi
[ -z "$vendor_update" ] || [ -n "$backup" ] || fail "--vendor-update needs --backup"
# Absolute paths: the build runs from the repository root.
if [ -n "$backup" ]; then
    [ -f "$backup/flash.bin" ] || fail "$backup is not a backup: it has no flash.bin"
    backup=$(cd "$backup" && pwd)
fi
if [ -n "$vendor_update" ]; then
    [ -f "$vendor_update" ] || fail "no vendor package at $vendor_update"
    vendor_update="$(cd "$(dirname "$vendor_update")" && pwd)/$(basename "$vendor_update")"
fi
if [ -n "$profile" ] || [ -n "$variant" ]; then
    case "$profile" in
    "" | .* | */*) fail "$usage" ;;
    esac
    case "$variant" in
    release | dev | measure) ;;
    *) fail "$usage" ;;
    esac
    profile_dir="$root/profiles/keys/$profile"
    recipe="$profile_dir/recipe-$variant.toml"
    [ -f "$recipe" ] || fail "no recipe for '$profile' '$variant': $recipe is missing"
    brand="$profile_dir/brand.toml"
    if [ -f "$brand" ]; then
        CARDROID_BRAND_TITLE=$(sed -n 's/^title *= *"\(.*\)" *$/\1/p' "$brand")
        export CARDROID_BRAND_TITLE
    fi
fi

command -v zig >/dev/null 2>&1 || fail "zig not found: install it (ziglang.org, or 'brew install zig')"
command -v cargo-zigbuild >/dev/null 2>&1 ||
    fail "cargo-zigbuild not found: install it with 'cargo install cargo-zigbuild'"
rustup target list --installed 2>/dev/null | grep -qx "$TARGET" ||
    fail "the Rust target $TARGET is missing: run 'rustup target add $TARGET'"

if command -v brew >/dev/null 2>&1; then
    brew_prefix=$(brew --prefix)
    # OpenSSL's Configure needs Perl's FindBin, which some host Perls lack; Homebrew's has it.
    PATH="$brew_prefix/bin:$PATH"
    export PATH
    # The agent's build script runs on the host and links the host's OpenSSL; the key's
    # OpenSSL is always the vendored one, whatever OPENSSL_DIR says.
    if [ -z "${OPENSSL_DIR:-}" ] && [ -d "$brew_prefix/opt/openssl@3" ]; then
        OPENSSL_DIR="$brew_prefix/opt/openssl@3"
        export OPENSSL_DIR
    fi
fi
unset OPENSSL_NO_VENDOR

cd "$root"
cargo zigbuild --target "$TARGET" --profile key -p key-agent --bin cardroid-key-agent
mkdir -p "$out"
cp "$cargo_out/$TARGET/key/cardroid-key-agent" "$out/cardroid-key-agent"

# The shim is loaded by the vendor's dynamic loader into the vendor service, so it may
# depend on nothing but the C library that service already links (musl's libc.so).
zig cc -target arm-linux-musleabihf -shared -fPIC -Os -s -Wall -Wextra -Werror \
    -o "$out/cardroid-shim.so" contrib/key/cardroid-shim.c
readelf=$(command -v llvm-readelf || command -v readelf || true)
[ -n "$readelf" ] || fail "llvm-readelf or readelf is needed to check cardroid-shim.so"
needed=$("$readelf" -d "$out/cardroid-shim.so" | sed -n 's/.*(NEEDED).*\[\(.*\)\].*/\1/p' | tr '\n' ' ')
[ "$needed" = "libc.so " ] || fail "cardroid-shim.so needs '$needed', expected only libc.so"
# zig compiles against musl 1.2 headers, but a key may run an older musl (the smartBox has
# 1.1.16). On 32-bit ARM, musl 1.2 changed time_t and every struct and socket option built on
# it, so the shim may only call functions whose ABI is the same in both: anything else here
# would silently misbehave on the key.
abi_safe=" __errno_location close connect fcntl fsync getenv getpid memcpy memset poll read recv snprintf socket \
strcmp strlen strtol syscall unsetenv vsnprintf write "
for sym in $("$readelf" --dyn-syms "$out/cardroid-shim.so" | awk '$7 == "UND" && $8 != "" { print $8 }'); do
    case "$abi_safe" in
    *" ${sym%%@*} "*) ;;
    *) fail "cardroid-shim.so calls $sym, which is not on the musl 1.1/1.2 ABI-safe list in build.sh" ;;
    esac
done

bytes() { wc -c <"$1" | tr -d ' '; }
packed=$(xz -9e -c "$out/cardroid-key-agent" | wc -c | tr -d ' ')
echo "target/key/cardroid-key-agent: $(bytes "$out/cardroid-key-agent") bytes ($packed with xz -9e)"
echo "target/key/cardroid-shim.so: $(bytes "$out/cardroid-shim.so") bytes, needs only libc.so"

[ -n "$profile" ] || exit 0

# This key's own files, made once and kept across builds.
keydir="$root/local/key/$profile"
mkdir -p "$keydir"
if [ ! -f "$keydir/pairing.token" ]; then
    (umask 077 && head -c 32 /dev/urandom >"$keydir/pairing.token")
    echo "created local/key/$profile/pairing.token (the companion app needs this same file)"
fi
if [ ! -f "$keydir/hu_cert.pem" ] || [ ! -f "$keydir/hu_key.pem" ]; then
    command -v openssl >/dev/null 2>&1 || fail "openssl is needed to create the head-unit pair"
    (umask 077 && openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
        -subj "/O=cardroid key head unit" \
        -keyout "$keydir/hu_key.pem" -out "$keydir/hu_cert.pem" 2>/dev/null) ||
        fail "openssl could not create the head-unit pair"
    chmod 644 "$keydir/hu_cert.pem"
    echo "created local/key/$profile/hu_cert.pem and hu_key.pem"
fi
if [ ! -f "$keydir/agent.toml" ] && [ -f "$profile_dir/agent.toml" ]; then
    cp "$profile_dir/agent.toml" "$keydir/agent.toml"
    echo "created local/key/$profile/agent.toml (edit it, then stage again)"
elif [ -f "$profile_dir/agent.toml" ]; then
    # The copy is the user's; settings the profile gained since are only pointed out.
    for key in $(sed -n 's/^\([a-z_][a-z_]*\) *=.*/\1/p' "$profile_dir/agent.toml"); do
        grep -q "^[# ]*$key *=" "$keydir/agent.toml" ||
            echo "note: local/key/$profile/agent.toml has no '$key' (the profile sets it: see $profile_dir/agent.toml)"
    done
fi

# The payload: the recipe and every file it puts, nothing else.
stage="$keydir/$variant"
rm -rf "$stage"
mkdir -p "$stage"
cp "$recipe" "$stage/recipe.toml"
cardroid_key="$cargo_out/release/cardroid-key"
# The branding is rendered, not copied (the measure image keeps the vendor's look).
if grep -q '^src *= *"brand/' "$recipe" || [ -n "$backup" ]; then
    cargo build -q --release -p key-tool --bin cardroid-key
fi
if grep -q '^src *= *"brand/' "$recipe"; then
    [ -f "$brand" ] || fail "recipe-$variant.toml puts brand/ files but $brand is missing"
    "$cardroid_key" brand --profile "$brand" --out "$stage/brand" >/dev/null
fi
for src in $(sed -n 's/^src *= *"\(.*\)" *$/\1/p' "$recipe"); do
    if [ -f "$stage/$src" ]; then
        continue
    fi
    found=""
    for dir in "$keydir" "$profile_dir" "$root/contrib/key" "$out"; do
        if [ -f "$dir/$src" ]; then
            found="$dir/$src"
            break
        fi
    done
    [ -n "$found" ] || fail "$src, which recipe-$variant.toml puts, is in none of local/key/$profile/, profiles/keys/$profile/, contrib/key/, target/key/"
    mkdir -p "$(dirname "$stage/$src")"
    cp -p "$found" "$stage/$src"
done

image="local/key/$profile/$variant.bin"
echo
if [ -z "$backup" ]; then
    echo "staged local/key/$profile/$variant/. To build the image, give a verified backup of this key"
    echo "and, to update the vendor's software at the same time, the vendor's package:"
    echo "  contrib/key/fetch-vendor-update.sh $profile"
    echo "  contrib/key/build.sh $profile $variant --backup backup/<date>-<label> \\"
    echo "      --vendor-update local/firmware/$profile/<version>/update.img"
    exit 0
fi

"$cardroid_key" verify "$backup" >/dev/null || fail "$backup does not verify: make a new backup"
vendor_profile="$profile_dir/vendor.toml"
set -- image --base "$backup/flash.bin" --recipe "$stage/recipe.toml" --out "$root/$image"
if [ -n "$vendor_update" ]; then
    [ -f "$vendor_profile" ] || fail "--vendor-update needs $vendor_profile"
    tested=$(sed -n 's/^tested_version *= *"\(.*\)" *$/\1/p' "$vendor_profile")
    package_version=""
    if [ -f "$(dirname "$vendor_update")/version.json" ]; then
        package_version=$(grep -o '"appver": *"[^"]*"' "$(dirname "$vendor_update")/version.json" |
            head -n 1 | sed 's/.*: *"\([^"]*\)"$/\1/')
    fi
    if [ "$package_version" != "$tested" ]; then
        echo "warning: the recipes were checked against vendor version $tested, this package is" \
            "${package_version:-of unknown version}: review the image before flashing" >&2
    fi
    set -- "$@" --vendor-update "$vendor_update" --vendor-profile "$vendor_profile"
fi
rm -f "$root/$image"
"$cardroid_key" "$@"
echo
echo "built $image. Check the plan (it writes nothing), then flash with the key in FEL mode:"
echo "  ./target/release/cardroid-key flash --backup $backup --image $image --dry-run"
echo "  ./target/release/cardroid-key flash --backup $backup --image $image --keep-drifted"
echo "--keep-drifted leaves the partitions the vendor changed while the key ran as the key has them."
