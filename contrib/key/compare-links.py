#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Compares the two links a key agent's black box recorded: what the phone sent against what the
car got, and what the car sent against what the phone got.

In Android Auto mode the relay must pass every message unchanged: the one-by-one lines
("from phone:" / "to car:", "from car:" / "to phone:") must match in order. Full screen is the
exception: there the car gets the companion's pictures and the phone's video stays on the key, so
the comparison stops at the first full-screen line ("Mode(Mirror)") of a session.

Usage: compare-links.py <cardroid-blackbox.log> [--session N]  (default: the last session)
Exit status 0 when the links match, 1 when they differ, 2 on bad input.
"""

import re
import sys

LINE = re.compile(r"\] INFO \S+: (from phone|to car|from car|to phone): (.*)$")


def sessions(lines):
    current = []
    out = [current]
    for line in lines:
        if " started (boot " in line:
            current = []
            out.append(current)
        current.append(line)
    return [s for s in out if s]


def links(session):
    sides = {"from phone": [], "to car": [], "from car": [], "to phone": []}
    for line in session:
        if "Mode(Mirror)" in line:
            break
        m = LINE.search(line)
        if m:
            sides[m.group(1)].append(m.group(2))
    return sides


def compare(name, sent, got):
    if sent == got:
        print(f"{name}: {len(sent)} messages, identical")
        return True
    print(f"{name}: DIFFER ({len(sent)} sent, {len(got)} got)")
    for i, (a, b) in enumerate(zip(sent, got)):
        if a != b:
            print(f"  first difference at #{i}:\n    sent {a}\n    got  {b}")
            break
    else:
        longer = sent if len(sent) > len(got) else got
        print(f"  extra: {longer[min(len(sent), len(got))]}")
    return False


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    with open(argv[1], encoding="utf-8", errors="replace") as f:
        all_sessions = sessions(f.read().splitlines())
    index = -1
    if "--session" in argv:
        index = int(argv[argv.index("--session") + 1])
    s = links(all_sessions[index])
    ok = compare("phone -> car", s["from phone"], s["to car"])
    ok &= compare("car -> phone", s["from car"], s["to phone"])
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
