#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Waits until the agent listens for the vendor service, at most a few seconds, before the
# vendor service starts: a car switches the key to accessory mode the moment it appears, and
# that first open must meet the agent rather than fall back to stock. Exits 0 once the socket is
# there, 1 when it gave up (the vendor service then starts anyway, and the shim falls back to
# stock until the agent is up). Written for busybox sh.
#
# Usage: wait-agent.sh [socket] [seconds]   (defaults: /tmp/cardroid-vendor.sock, 3; it waits at most
# one second more than that)

socket=${1:-/tmp/cardroid-vendor.sock}
limit=${2:-3}
start=$(date +%s)
while [ ! -S "$socket" ]; do
    # Whole seconds only: give up once more than the limit has passed (so it waits N to N+1 s).
    [ $(($(date +%s) - start)) -le "$limit" ] || exit 1
    # A tenth of a second where sleep takes fractions, a second where it does not.
    sleep 0.1 2>/dev/null || sleep 1
done
