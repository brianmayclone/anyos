// SPDX-License-Identifier: MIT
// Requests above 256 bytes have to be answered in full. Programs in a sandbox
// cannot fall back to /dev/urandom.
#include <fcntl.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>

static unsigned char data[70000];

static int filled(size_t n) {
    // The last 32 bytes are zero by chance only once in 2^256 runs.
    for (size_t i = n - 32; i < n; i++)
        if (data[i]) return data[n] == 0;
    return 0;
}

int main(void) {
    static const size_t sizes[] = {32, 256, 257, 4096, 5000, 65536};
    int ok = getrandom(data, 0, 0) == 0, fd = open("/dev/urandom", O_RDONLY);
    for (size_t i = 0; i < sizeof sizes / sizeof *sizes; i++) {
        for (int file = 0; file < 2; file++) {
            memset(data, 0, sizeof data);
            ssize_t n = file ? read(fd, data, sizes[i]) : getrandom(data, sizes[i], 0);
            if (n != (ssize_t)sizes[i] || !filled(sizes[i])) {
                printf("%s of %zu bytes: %zd\n", file ? "read" : "getrandom", sizes[i], n);
                ok = 0;
            }
        }
    }
    static const struct { const char *path; unsigned minor; } devices[] = {
        {"/dev/full", 7}, {"/dev/random", 8}, {"/dev/urandom", 9}};
    for (int i = 0; i < 3; i++) {
        struct stat st;
        char link[32], name[64] = "";
        int d = open(devices[i].path, O_RDWR | O_CREAT | O_TRUNC, 0600);
        snprintf(link, sizeof link, "/proc/self/fd/%d", d);
        memset(data, 1, 5000);
        errno = 0;
        ssize_t written = write(d, data, 16);
        if (d < 0 || fstat(d, &st) || !S_ISCHR(st.st_mode) || st.st_rdev != makedev(1, devices[i].minor)
            || readlink(link, name, sizeof name - 1) < 0 || strcmp(name, devices[i].path)
            || (i ? written != 16 : written != -1 || errno != ENOSPC)
            || read(d, data, 5000) != 5000 || (!i && (data[0] || data[4999]))) {
            printf("%s: fd %d, shown as %s, wrote %zd\n", devices[i].path, d, name, written);
            ok = 0;
        }
        close(d);
    }
    puts(ok ? "linux-random: PASS" : "linux-random: FAIL");
    return !ok;
}
