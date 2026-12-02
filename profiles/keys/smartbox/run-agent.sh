#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Starts the agent in vendor mode with the files of its own directory (app/cardroid/ in the
# customer partition). supervisor.sh runs it and restarts it. The car-facing certificate comes
# from the vendor's own raa.crt next to this directory, so the car sees what it always saw.

dir=$(cd "$(dirname "$0")" && pwd)
exec "$dir/cardroid-key-agent" \
    --car accessory:/dev/usb_accessory \
    --phone unix-listen:/tmp/cardroid-vendor.sock \
    --config "$dir/agent.toml" \
    --certs "$dir" \
    --car-raa "$dir/../raa.crt" \
    --token-file "$dir/pairing.token" \
    --blackbox /mnt/UDISK/cardroid-blackbox.log
