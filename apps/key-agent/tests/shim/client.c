// SPDX-License-Identifier: GPL-3.0-or-later
//
// Test client for contrib/key/cardroid-shim.c: opens a path the way a key's vendor service opens
// the accessory device (read-write, close-on-exec), then either talks ("talk": writes "ping"
// and reads four bytes) or reads what is there ("read"). "reboot" instead calls reboot() with a
// command every kernel refuses (EPERM without the right, EINVAL with it): the shim's hook runs,
// the machine never reboots.

#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <errno.h>
#include <string.h>
#include <sys/reboot.h>
#include <unistd.h>

#define REFUSED_COMMAND 0x12345678

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: client <path> talk|read\n");
        return 2;
    }
    const char *preload = getenv("LD_PRELOAD");
    printf("LD_PRELOAD=%s\n", preload ? preload : "(unset)");
    if (strcmp(argv[2], "reboot") == 0) {
        int r = reboot(REFUSED_COMMAND);
        printf("reboot=%d refused=%d\n", r, r == -1 && (errno == EPERM || errno == EINVAL));
        return 0;
    }
    int fd = open(argv[1], O_RDWR | O_CLOEXEC);
    if (fd < 0) {
        perror("open");
        return 1;
    }
    printf("cloexec=%d\n", (fcntl(fd, F_GETFD) & FD_CLOEXEC) ? 1 : 0);
    if (strcmp(argv[2], "talk") == 0) {
        if (write(fd, "ping", 4) != 4) {
            perror("write");
            return 1;
        }
        char buf[4];
        size_t got = 0;
        while (got < sizeof buf) {
            ssize_t n = read(fd, buf + got, sizeof buf - got);
            if (n <= 0) {
                perror("read");
                return 1;
            }
            got += (size_t)n;
        }
        printf("got %.4s\n", buf);
    } else {
        char buf[64];
        ssize_t n = read(fd, buf, sizeof buf);
        if (n < 0) {
            perror("read");
            return 1;
        }
        printf("read %.*s\n", (int)n, buf);
    }
    close(fd);
    return 0;
}
