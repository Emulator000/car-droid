#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Makes the app's upload key once: local/signing/upload.jks (PKCS12, RSA 4096, 27 years) and
# local/signing/keystore.properties with its random password, both readable by you only and
# ignored by git (rule 2: keys never go into the repository). The Play Store's App Signing keeps
# the app's own signing key; this key only signs what you upload (and the APK you hand out
# yourself). Keep a copy of local/signing/ somewhere safe: a lost upload key can be reset through
# Play's support, but every APK you published yourself is tied to it.
#
# Usage: contrib/release/new-upload-key.sh    (refuses to replace an existing key)
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
dir="$root/local/signing"
[ -e "$dir/upload.jks" ] && { echo "$dir/upload.jks exists: not replacing it" >&2; exit 1; }
command -v keytool >/dev/null 2>&1 || { echo "keytool (from a JDK) is needed" >&2; exit 1; }
umask 077
mkdir -p "$dir"
pass=$(head -c 32 /dev/urandom | base64 | tr -d '/+=\n' | cut -c1-32)
keytool -genkeypair -noprompt -storetype PKCS12 -keystore "$dir/upload.jks" -alias cardroid-upload \
    -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Car Droid" \
    -storepass "$pass" -keypass "$pass" >/dev/null 2>&1
cat >"$dir/keystore.properties" <<PROPS
# Car Droid's upload key (made by contrib/release/new-upload-key.sh). Never commit this folder.
storeFile=upload.jks
storePassword=$pass
keyAlias=cardroid-upload
keyPassword=$pass
PROPS
echo "made $dir/upload.jks; its certificate:"
keytool -list -v -keystore "$dir/upload.jks" -storepass "$pass" -alias cardroid-upload 2>/dev/null |
    grep -E 'SHA256:|Valid from|Owner:'
echo "keep a copy of $dir somewhere safe"
