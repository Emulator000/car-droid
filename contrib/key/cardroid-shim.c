// SPDX-License-Identifier: GPL-3.0-or-later
//
// cardroid-shim: preloaded (LD_PRELOAD) into a wireless key's vendor Android Auto service. When
// the service opens the USB accessory device, the shim hands it a Unix socket to
// cardroid-key-agent instead, once the agent has answered with one byte, 'A', meaning it holds the
// real device for this session. With no agent, a refusing one ('R' or a close) or a silent one
// (timeout), the shim opens the real device and the key behaves as stock. Every other open
// passes through untouched.
//
// The service reboots the key itself (libc's reboot()): the shim first appends a line to the
// key's black box, with the address the call came from, and waits until it is on the storage,
// so a reboot by the service is told apart from a power loss.
//
// Environment, read once when the library loads and then removed together with LD_PRELOAD,
// so the programs the service starts do not load the shim:
//   CARDROID_SHIM_SOCKET      the agent's socket (default /tmp/cardroid-vendor.sock)
//   CARDROID_SHIM_PATH        the device to intercept (default /dev/usb_accessory)
//   CARDROID_SHIM_PROBE       optional log file, one line per event
//   CARDROID_SHIM_TIMEOUT_MS  how long to wait for the agent's answer (default 3000)
//   CARDROID_SHIM_BLACKBOX    the agent's black box, for the service's reboots (none: not kept)
//
// Opens go straight to the openat system call, never through libc's open, so the shim never
// calls itself.

#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

// Some C libraries define the large-file names as macros for the plain ones; the shim
// defines both as functions.
#undef open64
#undef openat64

#ifndef O_LARGEFILE
#define O_LARGEFILE 0
#endif

#define ACCEPT 'A'

static char sock_path[sizeof(((struct sockaddr_un *)0)->sun_path)] = "/tmp/cardroid-vendor.sock";
static char dev_path[256] = "/dev/usb_accessory";
static char probe_path[256];
static char blackbox_path[256];
static int timeout_ms = 3000;

// Copies an environment value into a fixed buffer; a value that does not fit is ignored.
static void copy_env(char *dst, size_t size, const char *name) {
    const char *value = getenv(name);
    if (value != NULL && value[0] != '\0' && strlen(value) < size) {
        memcpy(dst, value, strlen(value) + 1);
    }
}

// Appends one line to the probe log, if there is one. Keeps errno.
static void probe(const char *fmt, ...) {
    if (probe_path[0] == '\0') {
        return;
    }
    int saved = errno;
    char line[512];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(line, sizeof line - 1, fmt, ap);
    va_end(ap);
    if (n >= 0) {
        if ((size_t)n > sizeof line - 2) {
            n = (int)(sizeof line - 2);
        }
        line[n++] = '\n';
        int fd = (int)syscall(SYS_openat, AT_FDCWD, probe_path,
                              O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC | O_LARGEFILE, 0644);
        if (fd >= 0) {
            ssize_t written = write(fd, line, (size_t)n);
            (void)written;
            close(fd);
        }
    }
    errno = saved;
}

// The seconds since boot from /proc/uptime ("123.45"), "?" where it cannot be read.
static void uptime(char *out, size_t size) {
    memcpy(out, "?", 2);
    int fd = (int)syscall(SYS_openat, AT_FDCWD, "/proc/uptime", O_RDONLY | O_CLOEXEC);
    if (fd < 0) {
        return;
    }
    char buf[64];
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) {
        return;
    }
    size_t len = 0;
    while (len < (size_t)n && len + 1 < size && buf[len] != ' ' && buf[len] != '\n') {
        len++;
    }
    memcpy(out, buf, len);
    out[len] = '\0';
}

// Appends one line to the black box, stamped like the agent's own lines, and waits until it is
// on the storage: the key may reboot right after. Keeps errno.
static void blackbox(const char *fmt, ...) {
    if (blackbox_path[0] == '\0') {
        return;
    }
    int saved = errno;
    char at[32];
    uptime(at, sizeof at);
    char line[512];
    int head = snprintf(line, sizeof line, "[%9s] ", at);
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(line + head, sizeof line - (size_t)head - 1, fmt, ap);
    va_end(ap);
    if (head > 0 && n >= 0) {
        size_t len = (size_t)head + (size_t)n;
        if (len > sizeof line - 2) {
            len = sizeof line - 2;
        }
        line[len++] = '\n';
        int fd = (int)syscall(SYS_openat, AT_FDCWD, blackbox_path,
                              O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC | O_LARGEFILE, 0644);
        if (fd >= 0) {
            ssize_t written = write(fd, line, len);
            (void)written;
            fsync(fd);
            close(fd);
        }
    }
    errno = saved;
}

__attribute__((constructor)) static void cardroid_shim_init(void) {
    copy_env(sock_path, sizeof sock_path, "CARDROID_SHIM_SOCKET");
    copy_env(dev_path, sizeof dev_path, "CARDROID_SHIM_PATH");
    copy_env(probe_path, sizeof probe_path, "CARDROID_SHIM_PROBE");
    copy_env(blackbox_path, sizeof blackbox_path, "CARDROID_SHIM_BLACKBOX");
    const char *timeout = getenv("CARDROID_SHIM_TIMEOUT_MS");
    if (timeout != NULL && timeout[0] != '\0') {
        char *end;
        long value = strtol(timeout, &end, 10);
        if (*end == '\0' && value > 0 && value <= 60000) {
            timeout_ms = (int)value;
        }
    }
    unsetenv("LD_PRELOAD");
    unsetenv("CARDROID_SHIM_SOCKET");
    unsetenv("CARDROID_SHIM_PATH");
    unsetenv("CARDROID_SHIM_PROBE");
    unsetenv("CARDROID_SHIM_TIMEOUT_MS");
    unsetenv("CARDROID_SHIM_BLACKBOX");
    probe("loaded pid=%d", (int)getpid());
}

static int needs_mode(int flags) {
#ifdef O_TMPFILE
    if ((flags & O_TMPFILE) == O_TMPFILE) {
        return 1;
    }
#endif
    return (flags & O_CREAT) != 0;
}

static int is_device(int dirfd, const char *path, int flags) {
    return path != NULL && (flags & O_CREAT) == 0 && (dirfd == AT_FDCWD || path[0] == '/') &&
           strcmp(path, dev_path) == 0;
}

// Connects to the agent and waits for its answer. Returns the socket when the agent accepted,
// -1 otherwise (after logging why).
static int agent_open(int flags) {
    int fd = socket(AF_UNIX, SOCK_STREAM | ((flags & O_CLOEXEC) ? SOCK_CLOEXEC : 0), 0);
    if (fd < 0) {
        probe("open %s: no agent errno=%d", dev_path, errno);
        return -1;
    }
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof addr);
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, sock_path, strlen(sock_path) + 1);
    int r;
    do {
        r = connect(fd, (struct sockaddr *)&addr, sizeof addr);
    } while (r < 0 && errno == EINTR);
    if (r < 0) {
        probe("open %s: no agent errno=%d", dev_path, errno);
        close(fd);
        return -1;
    }
    // poll's timeout is an int of milliseconds in every musl; SO_RCVTIMEO's struct timeval
    // changed size in musl 1.2 on 32-bit ARM, and a key may run an older musl.
    struct pollfd pfd = {fd, POLLIN, 0};
    do {
        r = poll(&pfd, 1, timeout_ms);
    } while (r < 0 && errno == EINTR);
    if (r == 0) {
        probe("open %s: agent timeout", dev_path);
        close(fd);
        return -1;
    }
    char answer = 0;
    ssize_t n = -1;
    if (r > 0) {
        do {
            n = recv(fd, &answer, 1, MSG_DONTWAIT);
        } while (n < 0 && errno == EINTR);
    }
    if (n == 1 && answer == ACCEPT) {
        if (flags & O_NONBLOCK) {
            fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
        }
        probe("open %s: agent", dev_path);
        return fd;
    }
    probe("open %s: agent refused", dev_path);
    close(fd);
    return -1;
}

static int shim_openat(int dirfd, const char *path, int flags, mode_t mode) {
    if (is_device(dirfd, path, flags)) {
        int fd = agent_open(flags);
        if (fd >= 0) {
            return fd;
        }
    }
    return (int)syscall(SYS_openat, dirfd, path, flags | O_LARGEFILE, mode);
}

// Reads open's optional mode argument, which callers pass only with O_CREAT or O_TMPFILE.
// `flags` must be the function's last named parameter.
#define OPTIONAL_MODE(flags, mode)                                                             \
    do {                                                                                       \
        if (needs_mode(flags)) {                                                               \
            va_list ap;                                                                        \
            va_start(ap, flags);                                                               \
            (mode) = va_arg(ap, mode_t);                                                       \
            va_end(ap);                                                                        \
        }                                                                                      \
    } while (0)

int open(const char *path, int flags, ...) {
    mode_t mode = 0;
    OPTIONAL_MODE(flags, mode);
    return shim_openat(AT_FDCWD, path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    mode_t mode = 0;
    OPTIONAL_MODE(flags, mode);
    return shim_openat(AT_FDCWD, path, flags, mode);
}

int openat(int dirfd, const char *path, int flags, ...) {
    mode_t mode = 0;
    OPTIONAL_MODE(flags, mode);
    return shim_openat(dirfd, path, flags, mode);
}

int openat64(int dirfd, const char *path, int flags, ...) {
    mode_t mode = 0;
    OPTIONAL_MODE(flags, mode);
    return shim_openat(dirfd, path, flags, mode);
}

// The vendor service reboots the key: the black box gets the line first, then the system call
// is made exactly as musl's reboot() makes it.
int reboot(int cmd) {
    blackbox("vendor reboot(0x%x) from %p", (unsigned)cmd, __builtin_return_address(0));
    probe("reboot 0x%x", (unsigned)cmd);
    return (int)syscall(SYS_reboot, (int)0xfee1dead, 672274793, cmd);
}
