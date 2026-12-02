#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy to /mnt/UDISK/cardroid-dev/run.sh on a key running the measure (or dev) image: 20 seconds
# after boot it measures CPU load and free memory for 300 seconds (start an Android Auto
# session and use it in that time), then copies the shim's log. The results land in this boot's
# run.out (cardroid-dev/boot-<n>/). Encryption speed is aes.sh, measured without a session.

: "${CARDROID_DIR:?run this through dev-hook.sh, which sets CARDROID_DIR}"

sleep 20
echo "== cpu"
"$CARDROID_DIR"/cardroid-key-agent measure cpu --seconds 300
echo
echo "== shim"
cat /tmp/cardroid-shim.log 2>&1
