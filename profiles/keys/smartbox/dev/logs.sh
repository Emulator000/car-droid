#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy to /mnt/UDISK/cardroid-dev/run.sh on a key running the dev image: for 30 minutes after
# boot, every 10 seconds, it copies the agent's log, the shim's log and a snapshot (running
# processes, /tmp/cardroid, the mounts, whether the shim is loaded into the vendor service) into this
# boot's folder (cardroid-dev/boot-<n>/, see dev-hook.sh) when they changed (only then, to spare
# the flash).

out=${CARDROID_BOOT_DIR:-/mnt/UDISK/cardroid-dev}
keep() {
    cmp -s "$1" "$2" || cp "$1" "$2"
}
rounds=0
while [ "$rounds" -lt 180 ]; do
    for src in /tmp/cardroid/agent.log /tmp/cardroid-shim.log; do
        [ -f "$src" ] && keep "$src" "$out/$(basename "$src")"
    done
    {
        ps
        echo
        ls -la /tmp/cardroid /tmp/cardroid-vendor.sock 2>&1
        echo
        mount
        echo
        # Is the shim loaded into the vendor service?
        for pid in $(pidof raaservice); do
            echo "raaservice $pid:"
            grep cardroid "/proc/$pid/maps" || echo "  (no cardroid mapping)"
        done
    } >/tmp/cardroid-state.txt 2>&1
    keep /tmp/cardroid-state.txt "$out/state.txt"
    rounds=$((rounds + 1))
    sleep 10
done
