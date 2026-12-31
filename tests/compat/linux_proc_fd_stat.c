// SPDX-License-Identifier: MIT
// stat through /proc/self/fd/N describes the open file of the program,
// also when its name is gone. lstat describes the link.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { \
    printf("linux_proc_fd_stat: FAIL line %d: %s (%s)\n", __LINE__, #x, strerror(errno)); \
    return 1; } } while (0)

static int same(const char *name, const struct stat *want) {
    struct stat st;
    struct statx sx;
    CHECK(stat(name, &st) == 0);
    CHECK(st.st_mode == want->st_mode && st.st_ino == want->st_ino && st.st_dev == want->st_dev);
    CHECK(st.st_size == want->st_size && st.st_rdev == want->st_rdev);
    CHECK(statx(AT_FDCWD, name, 0, STATX_BASIC_STATS, &sx) == 0);
    CHECK(sx.stx_mode == want->st_mode && sx.stx_ino == want->st_ino && sx.stx_size == (unsigned long long)want->st_size);
    CHECK(lstat(name, &st) == 0 && S_ISLNK(st.st_mode));
    return 0;
}

static int look(pid_t pid, int fd) {
    char name[64];
    struct stat want;
    CHECK(fstat(fd, &want) == 0);
    snprintf(name, sizeof name, "/proc/%d/fd/%d", pid, fd);
    return same(name, &want);
}

static int look_own(int fd) {
    char name[64];
    struct stat want, st;
    CHECK(fd >= 0 && fstat(fd, &want) == 0);
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    if (same(name, &want) || look(getpid(), fd)) return 1;
    int dir = open("/proc/self/fd", O_RDONLY | O_DIRECTORY);
    snprintf(name, sizeof name, "%d", fd);
    CHECK(dir >= 0 && fstatat(dir, name, &st, 0) == 0 && st.st_mode == want.st_mode && st.st_ino == want.st_ino);
    CHECK(close(dir) == 0);
    return 0;
}

int main(void) {
    static const char *const names[] = {"/tmp", "/etc", "/etc/passwd", "/dev/null"};
    for (int i = 0; i < 4; i++) {
        int fd = open(names[i], O_RDONLY), path = open(names[i], O_PATH);
        if (look_own(fd) || look_own(path)) return printf("  with %s\n", names[i]), 1;
        CHECK(close(fd) == 0 && close(path) == 0);
    }
    char made[] = "/tmp/fdstatXXXXXX";
    int fd = mkstemp(made), ends[2];
    CHECK(fd >= 0 && write(fd, "hello", 5) == 5);
    if (look_own(fd)) return puts("  with a new file"), 1;
    CHECK(unlink(made) == 0);
    if (look_own(fd)) return puts("  with a deleted file"), 1;
    CHECK(pipe(ends) == 0);
    if (look_own(ends[0])) return puts("  with a pipe"), 1;
    CHECK(close(fd) == 0);
    char name[64];
    struct stat st;
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    errno = 0;
    CHECK(stat(name, &st) == -1 && errno == ENOENT);
    puts("linux_proc_fd_stat: PASS");
    return 0;
}
