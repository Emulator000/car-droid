#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Takes the place of the vendor's lyUpdate.sh in Car Droid images. The vendor's script
# starts the vendor's updater and its web page; installing a vendor update from that page would
# replace the key's apps and remove Car Droid. Instead, this stops the web server the base
# system starts (and any updater), so updates are always built on a PC from the vendor's own
# package plus Car Droid's changes (docs/development.md). Written for busybox sh.
#
# The base system starts its web server after the vendor start script, so this keeps watching
# for a minute after boot.

tries=0
while [ "$tries" -lt 60 ]; do
    killall httpd update 2>/dev/null
    tries=$((tries + 1))
    sleep 1
done
