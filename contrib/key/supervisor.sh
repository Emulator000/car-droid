#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Keeps the key agent running next to the vendor service, and gives up when it keeps
# crashing: the shim then finds no agent and the vendor service drives the car alone, as on a
# stock key. Written for busybox sh.
#
# Usage: supervisor.sh <command> [args...]
#
# Environment (all optional):
#   CARDROID_LOG              log file, the command's output is appended to it [/tmp/cardroid/agent.log]
#   CARDROID_LOG_MAX          bytes above which the log is cut to its last half before a start [524288]
#   CARDROID_MAX_STARTS       starts within the window after which it gives up [5]
#   CARDROID_WINDOW_S         the window, in seconds [60]
#   CARDROID_RESTART_DELAY_S  pause after each exit, in seconds [1]

log=${CARDROID_LOG:-/tmp/cardroid/agent.log}
log_max=${CARDROID_LOG_MAX:-524288}
max_starts=${CARDROID_MAX_STARTS:-5}
window=${CARDROID_WINDOW_S:-60}
delay=${CARDROID_RESTART_DELAY_S:-1}

if [ $# -eq 0 ]; then
    echo "usage: supervisor.sh <command> [args...]" >&2
    exit 2
fi
mkdir -p "$(dirname "$log")"

note() {
    echo "cardroid supervisor: $*" >>"$log"
}

# Keeps the log in RAM-sized bounds (it lives in /tmp): only the newest half survives.
trim_log() {
    [ -f "$log" ] || return 0
    size=$(($(wc -c <"$log")))
    if [ "$size" -gt "$log_max" ]; then
        tail -c $((log_max / 2)) "$log" >"$log.cut" && mv "$log.cut" "$log"
        note "log cut to its last $((log_max / 2)) bytes"
    fi
}

starts=""
while :; do
    now=$(date +%s)
    kept=""
    count=0
    for t in $starts; do
        if [ $((now - t)) -lt "$window" ]; then
            kept="$kept $t"
            count=$((count + 1))
        fi
    done
    starts=$kept
    if [ "$count" -ge "$max_starts" ]; then
        note "giving up after $count starts in $window s; the vendor service runs alone"
        exit 0
    fi
    trim_log
    starts="$starts $now"
    note "starting $*"
    "$@" >>"$log" 2>&1
    note "exited with status $?"
    sleep "$delay"
done
