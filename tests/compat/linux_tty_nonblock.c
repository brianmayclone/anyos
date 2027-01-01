// SPDX-License-Identifier: MIT
/* A terminal opened with O_NONBLOCK does not wait for keys. Programs that draw
 * themselves drop what is left of the input this way before they end.
 *   lxe run /opt/linux_tty_nonblock
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <termios.h>
#include <unistd.h>

static int failures;

static void check(int ok, const char *what) {
    if (!ok) {
        failures++;
        printf("linux_tty_nonblock: FAILED %s (errno %d)\n", what, errno);
    }
}

/* Reads what was typed ahead, then the call has to return without a key. */
static int empties(int fd) {
    char keys[64];
    ssize_t n;
    while ((n = read(fd, keys, sizeof keys)) > 0) {}
    return n == -1 && errno == EAGAIN;
}

/* tmux refuses a terminal called /dev/tty. The name leads back to it. */
static void named(void) {
    char name[64] = "";
    struct stat by_name, by_fd;
    check(ttyname_r(0, name, sizeof name) == 0 && !strncmp(name, "/dev/pts/", 9), "ttyname");
    check(stat(name, &by_name) == 0 && fstat(0, &by_fd) == 0 && S_ISCHR(by_fd.st_mode)
              && by_name.st_ino == by_fd.st_ino && by_name.st_dev == by_fd.st_dev
              && by_name.st_rdev == by_fd.st_rdev && major(by_fd.st_rdev) == 136, "stat of the terminal");
    int fd = open(name, O_RDWR | O_NOCTTY | O_CLOEXEC);
    check(fd >= 0 && isatty(fd) && access(name, R_OK | W_OK) == 0, "open by name");
    close(fd);
    check(open("/dev/pts/4000000000", O_RDWR | O_NOCTTY) == -1 && errno == ENOENT, "a terminal that does not exist");
}

int main(void) {
    named();
    struct termios old, raw;
    alarm(10); /* a read that waits ends the test */
    if (tcgetattr(0, &old)) { perror("linux_tty_nonblock: FAILED no terminal"); return 1; }
    int fd = open("/dev/tty", O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    check(fd >= 0, "open");
    check(fcntl(fd, F_GETFL) & O_NONBLOCK, "O_NONBLOCK kept");
    check(fcntl(fd, F_GETFD) == FD_CLOEXEC, "O_CLOEXEC kept");
    check(empties(fd), "read of whole lines");
    raw = old;
    cfmakeraw(&raw);
    tcsetattr(0, TCSANOW, &raw);
    int empty = empties(fd);
    tcsetattr(0, TCSANOW, &old);
    check(empty, "read of single keys");
    check(!(fcntl(0, F_GETFL) & O_NONBLOCK), "standard input still waits");
    close(fd);
    fd = open("/dev/tty", O_RDWR);
    check(fd >= 0 && !(fcntl(fd, F_GETFL) & O_NONBLOCK), "open without O_NONBLOCK");
    check(fcntl(fd, F_GETFD) == 0, "open without O_CLOEXEC");
    if (!failures) puts("linux_tty_nonblock: PASS");
    return failures != 0;
}
