#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy to /mnt/UDISK/cardroid-dev/run.sh on a key running the dev or measure image (dev-hook.sh
# runs it at boot): records what the key runs (system, memory, flash, musl, busybox, and what
# the kernel offers for crypto) into this boot's run.out (cardroid-dev/boot-<n>/). The output
# describes this key (it may hold serial numbers): keep it under local/ and never commit it.

section() {
    echo
    echo "== $*"
}

section uname
uname -a
section cpuinfo
cat /proc/cpuinfo
section meminfo
cat /proc/meminfo
section mounts
cat /proc/mounts
section mtd
cat /proc/mtd
section df
df
section musl
# The musl loader prints its version when run without a program.
for loader in /lib/ld-musl-*.so.1; do
    [ -e "$loader" ] && "$loader" 2>&1 | head -n 3
done
section busybox
busybox --list 2>&1
section shim
cat /tmp/cardroid-shim.log 2>&1
# What the kernel offers for crypto: drivers (a hardware engine shows up with its own driver
# name and a higher priority), the user-space interfaces, and the kernel's configuration.
section crypto
cat /proc/crypto 2>&1
section crypto-devices
ls -la /dev 2>&1 | grep -i -E 'crypto|ce$|ss$|ce[0-9]|ss[0-9]|aes|sunxi|encry' || echo "(none)"
section kernel-config
if [ -r /proc/config.gz ]; then
    zcat /proc/config.gz | grep -E 'CRYPTO|SUNXI_CE|SUNXI_SS|SUN8I' || echo "(nothing matched)"
else
    echo "(no /proc/config.gz)"
fi
section kernel-modules
lsmod 2>&1
ls /lib/modules/*/ 2>&1 | head -50
