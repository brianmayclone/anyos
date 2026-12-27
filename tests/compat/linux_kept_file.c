/* SPDX-License-Identifier: MIT
 * The kernel keeps the pages of a library for a while after the last program
 * with it has ended. The next program must still see every change of the file,
 * and a removed file must not take up space.
 * Build: cc -static -O2 linux_kept_file.c -o linux_kept_file
 * linux_kept_file        all changes, in the current directory
 * linux_kept_file fill N allocate and touch N MiB, as a large program does */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { SIZE = 24 << 20, PAGE = 4096 };
static const char *const name = "kept-file", *const other = "kept-new";

#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_kept_file: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); fflush(stdout); _exit(1); } } while (0)

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void fill(const char *path, char value, int flags) {
    static char part[1 << 20];
    memset(part, value, sizeof part);
    int fd = open(path, O_WRONLY | O_CREAT | flags, 0644);
    CHECK(fd >= 0);
    for (int i = 0; i < SIZE; i += sizeof part) CHECK(write(fd, part, sizeof part) == sizeof part);
    CHECK(!fsync(fd) && !close(fd));
}

/* A program of its own maps `size` bytes, compares them and ends. */
static double look(char value, int size) {
    double from = now();
    pid_t child = fork();
    if (!child) {
        int fd = open(name, O_RDONLY);
        CHECK(fd >= 0 && lseek(fd, 0, SEEK_END) == size);
        const char *map = mmap(0, size, PROT_READ | PROT_EXEC, MAP_PRIVATE, fd, 0);
        CHECK(map != MAP_FAILED);
        for (int i = 0; i < size; i += PAGE / 2) if (map[i] != value) {
            printf("linux_kept_file: FAIL byte %d is %d, not %d\n", i, map[i], value);
            _exit(1);
        }
        _exit(0);
    }
    int status;
    CHECK(waitpid(child, &status, 0) == child && status == 0);
    return now() - from;
}

static long long space(void) {
    struct statvfs s;
    CHECK(!statvfs(".", &s));
    return (long long)s.f_bavail * s.f_frsize;
}

int main(int argc, char **argv) {
    if (argc > 2 && !strcmp(argv[1], "fill")) {
        size_t bytes = (size_t)atoi(argv[2]) << 20;
        char *at = mmap(0, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        CHECK(at != MAP_FAILED);
        for (size_t i = 0; i < bytes; i += PAGE) at[i] = i / PAGE;
        for (size_t i = 0; i < bytes; i += PAGE) CHECK(at[i] == (char)(i / PAGE));
        printf("linux_kept_file: PASS %s MiB in use\n", argv[2]);
        return 0;
    }
    unlink(name), unlink(other);
    fill(name, 1, O_TRUNC);
    double first = look(1, SIZE);
    sleep(3);
    printf("linux_kept_file: %.0f ms, later %.0f ms\n", first, look(1, SIZE));
    fill(name, 2, 0);
    look(2, SIZE);
    fill(name, 3, O_TRUNC);
    look(3, SIZE);
    fill(other, 4, O_TRUNC);
    CHECK(!rename(other, name));
    look(4, SIZE);
    CHECK(!truncate(name, SIZE / 2));
    look(4, SIZE / 2);
    fill(name, 5, O_TRUNC);
    look(5, SIZE);
    long long before = space();
    CHECK(!unlink(name) && open(name, O_RDONLY) < 0);
    double from = now();
    // Others write meanwhile, such as a download, and use up some of it again.
    while (space() - before < SIZE / 2) { CHECK(now() - from < 5000); usleep(20000); }
    printf("linux_kept_file: space free after %.0f ms\n", now() - from);
    fill(name, 6, O_TRUNC);
    look(6, SIZE);
    CHECK(!unlink(name));
    puts("linux_kept_file: PASS");
}
