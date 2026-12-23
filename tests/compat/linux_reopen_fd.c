// Opening /proc/self/fd/N gives a new description: its own position and its
// own access mode, also for a file without a name.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_reopen_fd: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); return 1; } } while (0)

static int again(int fd, int flags) {
    char path[64];
    snprintf(path, sizeof path, "/proc/self/fd/%d", fd);
    return open(path, flags | O_CLOEXEC);
}

static int check(int fd) {
    char b[8] = {0};
    struct stat s, t;
    int w = again(fd, O_RDWR);
    CHECK(w >= 0 && fstat(fd, &s) == 0 && fstat(w, &t) == 0 && s.st_ino == t.st_ino && s.st_dev == t.st_dev);
    CHECK(write(w, "hello world", 11) == 11);
    CHECK(lseek(fd, 0, SEEK_CUR) == 0);
    CHECK(fstat(fd, &s) == 0 && s.st_size == 11);
    int r = again(fd, O_RDONLY);
    CHECK(r >= 0 && read(r, b, 5) == 5 && !memcmp(b, "hello", 5));
    int one = again(r, O_WRONLY);
    if (one >= 0) close(one);
    CHECK(write(r, "x", 1) == -1 && errno == EBADF);
    CHECK(lseek(w, 0, SEEK_CUR) == 11 && lseek(fd, 0, SEEK_CUR) == 0);
    CHECK(ftruncate(w, 0) == 0 && lseek(w, 0, SEEK_SET) == 0 && write(w, "new", 3) == 3);
    CHECK(close(w) == 0);
    int q = again(fd, O_RDONLY);
    CHECK(q >= 0 && read(q, b, 8) == 3 && !memcmp(b, "new", 3));
    CHECK(close(q) == 0 && close(r) == 0);
    return 0;
}

int main(void) {
    char name[] = "/var/tmp/reopen-XXXXXX";
    int fd = mkstemp(name);
    CHECK(fd >= 0 && check(fd) == 0);
    // Two openings by name see the data of each other at once.
    int two = open(name, O_RDWR | O_CLOEXEC), end = open(name, O_WRONLY | O_APPEND | O_CLOEXEC);
    char b[16] = {0};
    CHECK(two >= 0 && end >= 0 && ftruncate(fd, 0) == 0 && lseek(fd, 0, SEEK_SET) == 0);
    CHECK(write(fd, "one", 3) == 3 && lseek(two, 0, SEEK_END) == 3);
    CHECK(write(end, "two", 3) == 3 && write(fd, "ONE", 3) == 3 && write(end, "3", 1) == 1);
    CHECK(lseek(two, 0, SEEK_SET) == 0 && read(two, b, sizeof b) == 7 && !memcmp(b, "oneONE3", 7));
    CHECK(pwrite(two, "x", 1, 0) == 1 && pread(fd, b, 2, 0) == 2 && !memcmp(b, "xn", 2));
    CHECK(close(two) == 0 && close(end) == 0 && lseek(fd, 0, SEEK_SET) == 0);
    CHECK(ftruncate(fd, 0) == 0 && unlink(name) == 0);
    puts("linux_reopen_fd: named ok");
    CHECK(check(fd) == 0);
    puts("linux_reopen_fd: PASS");
    return 0;
}
