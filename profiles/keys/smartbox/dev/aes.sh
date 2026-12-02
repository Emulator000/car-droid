#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy to /mnt/UDISK/cardroid-dev/run.sh on a key running the measure (or dev) image: 20 seconds
# after boot it measures AES-GCM speed for 10 seconds per cipher and direction. It keeps the CPU
# busy for about 40 seconds, so run it with no Android Auto session (no car connected). The
# result lands in this boot's run.out (cardroid-dev/boot-<n>/).

: "${CARDROID_DIR:?run this through dev-hook.sh, which sets CARDROID_DIR}"

sleep 20
echo "== aes"
"$CARDROID_DIR"/cardroid-key-agent measure aes --seconds 10
