#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The dev and measure images' hook, and the only part of them that writes to flash: it marks
# the boot in /mnt/UDISK/cardroid-dev/ (the MTP-visible storage) and runs the script found there,
# so a key can be examined without a shell on it. Written for busybox sh.
#
# Usage: dev-hook.sh <variant>
#
# Each boot gets its own folder, cardroid-dev/boot-<n>/, where `booted` and the script's output
# (`run.out`) go, and where the dev scripts write their files ($CARDROID_BOOT_DIR): nothing a boot
# wrote is overwritten by the next, so read a boot's files once the key has moved on (the
# storage service may not show files that change while it runs). The four newest boots are
# kept. Copy one of profiles/keys/<profile>/dev/*.sh to cardroid-dev/run.sh over MTP and power-cycle
# the key. The script finds this directory (the agent and the image's other files) in
# $CARDROID_DIR. CARDROID_DEV_ROOT replaces /mnt/UDISK (for tests).

variant=${1:-dev}
CARDROID_DIR=$(cd "$(dirname "$0")" && pwd)
export CARDROID_DIR
root=${CARDROID_DEV_ROOT:-/mnt/UDISK}
out="$root/cardroid-dev"

# The vendor's start script mounts /mnt/UDISK while this hook runs; give it 30 seconds.
if [ -z "${CARDROID_DEV_ROOT:-}" ]; then
    tries=0
    until grep -q ' /mnt/UDISK ' /proc/mounts; do
        tries=$((tries + 1))
        [ "$tries" -le 30 ] || exit 1
        sleep 1
    done
fi

mkdir -p "$out"
# One past the highest boot so far (numbers are never reused, even after pruning).
last=0
for dir in "$out"/boot-*; do
    k=${dir##*/boot-}
    case "$k" in
    "" | *[!0-9]*) continue ;;
    esac
    [ "$k" -gt "$last" ] && last=$k
done
n=$((last + 1))
CARDROID_BOOT_DIR="$out/boot-$n"
export CARDROID_BOOT_DIR
mkdir -p "$CARDROID_BOOT_DIR"
# Keep the four newest boots.
for dir in "$out"/boot-*; do
    k=${dir##*/boot-}
    case "$k" in
    "" | *[!0-9]*) continue ;;
    esac
    [ "$k" -gt $((n - 4)) ] || rm -rf "$dir"
done

{
    date
    echo "variant $variant"
    echo "boot $n"
} >"$CARDROID_BOOT_DIR/booted"
cp "$CARDROID_BOOT_DIR/booted" "$out/booted"
if [ -f "$out/run.sh" ]; then
    sh "$out/run.sh" >"$CARDROID_BOOT_DIR/run.out" 2>&1 &
fi
