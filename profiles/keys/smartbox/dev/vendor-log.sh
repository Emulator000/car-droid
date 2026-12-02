#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy to /mnt/UDISK/cardroid-dev/run.sh on a key running the dev image: what logs.sh collects, plus
# the vendor service's own log and the kernel log, kept in this boot's folder
# (cardroid-dev/boot-<n>/) as they come, so a session that ends (and the reboot the vendor service
# then does) leaves its last seconds behind. Read them once the key has booted again.
#
# The vendor service logs through Android's liblog into the kernel's log devices (/dev/log_*),
# which a reboot empties; logcat writes them to logcat.txt as they arrive. Its rotation keeps
# the newest few files (on the smartBox 16 KiB each, five of them), so a boot folder stays
# under about 100 KiB of a storage partition of 1.4 MiB. The log can hold the phone's Wi-Fi
# details: keep it under local/ and never commit it.

d=/mnt/UDISK/cardroid-dev
out=${CARDROID_BOOT_DIR:?run this through dev-hook.sh, which sets CARDROID_BOOT_DIR}
sh "$d/logs.sh" &
ls -l /dev/log_* >"$out/log-devices.txt" 2>&1
logcat -v time -f "$out/logcat.txt" -r 128 -n 2 >"$out/logcat.err" 2>&1 &
# The kernel log every 2 s for 10 minutes, written only when it changed.
i=0
while [ "$i" -lt 300 ]; do
    dmesg >/tmp/cardroid-dmesg.txt 2>&1
    cmp -s /tmp/cardroid-dmesg.txt "$out/dmesg.txt" || cp /tmp/cardroid-dmesg.txt "$out/dmesg.txt"
    i=$((i + 1))
    sleep 2
done
