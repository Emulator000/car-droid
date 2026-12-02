#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Downloads a key vendor's latest update package from the vendor's own server, checks it, and
# keeps it under local/firmware/<profile>/<version>/ (update.img and version.json). Build an
# image from it with: contrib/key/build.sh <profile> <variant> --backup <dir> --vendor-update
# local/firmware/<profile>/<version>/update.img
#
# Usage: contrib/key/fetch-vendor-update.sh <profile>
#
# The profile's vendor.toml names the vendor's version.json; the package's URL must be on the
# same server. The package's own MD5 and per-file sums are checked with `cardroid-key unpack-ota`.
# For tests and other layouts: CARDROID_VENDOR_TOML (the vendor.toml), CARDROID_FIRMWARE_DIR (instead
# of local/firmware) and CARDROID_KEY (the cardroid-key binary).
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)

fail() {
    echo "fetch-vendor-update.sh: $*" >&2
    exit 1
}

profile=${1:-}
case "$profile" in
"" | .* | */*) fail "usage: fetch-vendor-update.sh <profile>" ;;
esac
vendor=${CARDROID_VENDOR_TOML:-$root/profiles/keys/$profile/vendor.toml}
[ -f "$vendor" ] || fail "no vendor.toml for '$profile': $vendor is missing"
firmware=${CARDROID_FIRMWARE_DIR:-$root/local/firmware}
command -v curl >/dev/null 2>&1 || fail "curl is needed"

toml_value() {
    sed -n "s/^$1 *= *\"\\(.*\\)\" *\$/\\1/p" "$vendor" | head -n 1
}
# The first value of a JSON string field: the vendor's own entry comes before any test entries.
json_value() {
    grep -o "\"$1\": *\"[^\"]*\"" "$2" | head -n 1 | sed 's/.*: *"\([^"]*\)"$/\1/'
}
server() {
    printf '%s\n' "$1" | sed -n 's|^\([a-z]*://[^/]*\)/.*|\1|p'
}

version_url=$(toml_value version_url)
tested=$(toml_value tested_version)
[ -n "$version_url" ] || fail "$vendor has no version_url"

tmp="$firmware/$profile/.download"
rm -rf "$tmp"
mkdir -p "$tmp"
trap 'rm -rf "$tmp"' EXIT

curl -fsSL --max-time 60 -o "$tmp/version.json" "$version_url" ||
    fail "cannot read $version_url"
version=$(json_value appver "$tmp/version.json")
url=$(json_value url "$tmp/version.json")
case "$version" in
"" | *[!0-9A-Za-z._-]*) fail "the vendor's version.json has no usable appver" ;;
esac
[ -n "$url" ] && [ "$(server "$url")" = "$(server "$version_url")" ] ||
    fail "the package URL ($url) is not on the vendor's server ($(server "$version_url"))"

dest="$firmware/$profile/$version"
if [ -f "$dest/update.img" ]; then
    echo "already have $profile $version: $dest/update.img"
else
    echo "downloading $profile $version from $url"
    curl -fSL --max-time 900 -o "$tmp/update.img" "$url" || fail "cannot download $url"
    cardroid_key=${CARDROID_KEY:-$root/target/release/cardroid-key}
    if [ ! -x "$cardroid_key" ]; then
        (cd "$root" && cargo build -q --release -p key-tool --bin cardroid-key)
    fi
    "$cardroid_key" unpack-ota "$tmp/update.img" --out "$tmp/parts" >/dev/null ||
        fail "the package does not check out (MD5 or file sums): not kept"
    mkdir -p "$dest"
    mv "$tmp/update.img" "$tmp/version.json" "$dest/"
    echo "kept $dest/update.img"
fi

if [ "$version" != "$tested" ]; then
    echo "note: the recipes were checked against $tested; review them against $version before flashing"
fi
