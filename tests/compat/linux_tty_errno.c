// SPDX-License-Identifier: MIT
// A pipe is a valid descriptor without tty operations. O_PATH and closed
// descriptors must fail before dispatching any tty request.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <unistd.h>

static int probe(int fd, const char *kind, int expected) {
    struct termios mode = {0};
    struct winsize size = { .ws_row = 25, .ws_col = 80 };
    int group = getpgrp();
    const struct { unsigned long request; const char *name; void *arg; } cases[] = {
        { TCGETS, "TCGETS", &mode }, { TCSETS, "TCSETS", &mode },
        { TIOCGPGRP, "TIOCGPGRP", &group }, { TIOCSPGRP, "TIOCSPGRP", &group },
        { TIOCGWINSZ, "TIOCGWINSZ", &size }, { TIOCSWINSZ, "TIOCSWINSZ", &size },
    };
    int failures = 0;
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; ++i) {
        errno = 0;
        int rc = ioctl(fd, cases[i].request, cases[i].arg);
        int error = errno;
        if (rc != -1 || error != expected) {
            printf("linux_tty_errno: FAIL %s %s rc=%d errno=%d expected=-1/%d\n",
                   kind, cases[i].name, rc, error, expected);
            ++failures;
        }
    }
    return failures;
}

int main(void) {
    int p[2], failures = 0;
    if (pipe(p) < 0) {
        perror("pipe");
        ++failures;
    } else {
        failures += probe(p[0], "pipe", ENOTTY);
        if (close(p[0]) < 0) {
            perror("close pipe");
            ++failures;
        } else {
            failures += probe(p[0], "closed", EBADF);
        }
        close(p[1]);
    }
    int path = open("/", O_PATH);
    if (path < 0) {
        perror("open O_PATH");
        ++failures;
    } else {
        failures += probe(path, "O_PATH", EBADF);
        close(path);
    }
    if (failures) return 1;
    puts("linux_tty_errno: PASS");
    return 0;
}
