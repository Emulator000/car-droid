# Security

Car Droid runs a helper with the shell's rights on the phone, talks to the car over Android Auto and
rewrites the software of wireless adapters, so security reports matter to us.

## Reporting a vulnerability

Please report it privately through GitHub: on the repository's **Security** tab, choose **Report a
vulnerability**. Do not open a public issue for it. Include what is affected, how to reproduce it
and what an attacker could do. We will answer in the report and agree on a date before anything is
made public.

## Scope

In scope: the Android app and its helper, the key agent and shim, Car Droid Flasher and the desk
tools, the release files and the website.

Out of scope: Android Auto itself, the phone's system, and the vendors' own software on wireless
adapters (report those to their makers), and attacks that need the phone already unlocked in the
attacker's hands.

## What Car Droid does on purpose

- The helper starts through Android's wireless debugging, and Car Droid turns on adb's TCP mode on
  port 5555 so the helper can restart without a network. While it is on, computers already allowed
  for debugging can reach the phone over the network it is on; any other device makes the phone ask
  its owner. A phone restart turns it off.
- On a key, the app and the key's agent pair with a token of 32 random bytes; the key hands it only
  to an app on the key's own Wi-Fi.
- Release files are listed with their SHA-256 checksums on the releases page and on cardroid.cc.
