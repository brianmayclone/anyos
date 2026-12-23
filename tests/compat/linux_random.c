// SPDX-License-Identifier: MIT
// Requests above 256 bytes have to be answered in full. Programs in a sandbox
// cannot fall back to /dev/urandom.
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/random.h>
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
    puts(ok ? "linux-random: PASS" : "linux-random: FAIL");
    return !ok;
}
