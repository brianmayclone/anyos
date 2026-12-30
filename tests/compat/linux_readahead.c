// SPDX-License-Identifier: MIT
// Compare Linux file hints, descriptor errors and cursor semantics under LXE.
#define _GNU_SOURCE
#define _FILE_OFFSET_BITS 64
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int failed;

// readahead reports errno, posix_fadvise returns the error directly.
static void hint(int fd, off_t start, off_t count, int ahead, int advice, int line) {
    ssize_t rc = readahead(fd, start, (size_t)count);
    int error = rc == -1 ? errno : 0;
    int result = posix_fadvise(fd, start, count, POSIX_FADV_WILLNEED);
    if (rc != (ahead ? -1 : 0) || error != ahead || result != advice) {
        printf("linux_readahead: line %d readahead=%zd errno=%d fadvise=%d expected errors %d/%d\n",
               line, rc, error, result, ahead, advice);
        failed = 1;
    }
}
#define hints(fd, start, count, a, b) hint(fd, start, count, a, b, __LINE__)
#define check(test) do { if (!(test)) { printf("linux_readahead: FAIL line %d: %s\n", __LINE__, #test); failed = 1; } } while (0)

int main(void) {
    char name[] = "/tmp/readahead-XXXXXX";
    int fd = mkstemp(name);
    if (fd < 0) {
        perror("mkstemp");
        return 1;
    }
    static unsigned char data[8192 + 57], got[sizeof data];
    for (size_t i = 0; i < sizeof data; ++i)
        data[i] = (unsigned char)(i ^ (i >> 8));
    check(write(fd, data, sizeof data) == sizeof data);
    check(fsync(fd) == 0);
    check(lseek(fd, 37, SEEK_SET) == 37);
    hints(fd, 4095, 2, 0, 0);
    hints(fd, 100, 0, 0, 0);
    hints(fd, sizeof data - 1, 8192, 0, 0);
    hints(fd, sizeof data + 1, 512, 0, 0);
    hints(fd, INT64_MAX, 4096, 0, 0);
    hints(fd, -1, 128, 0, 0);
    hints(fd, 0, -1, sizeof(size_t) == 4 ? 0 : EINVAL, EINVAL);
    check(posix_fadvise(fd, 0, 1, 99) == EINVAL);
    check(lseek(fd, 0, SEEK_CUR) == 37);
    check(read(fd, got, 1) == 1 && got[0] == data[37]);
    check(pread(fd, got, sizeof got, 0) == sizeof got && !memcmp(got, data, sizeof data));
    check(close(fd) == 0);
    hints(fd, 0, 1, EBADF, EBADF);

    int dir = open("/tmp", O_RDONLY | O_DIRECTORY);
    int wr = open(name, O_WRONLY);
    int path = open(name, O_PATH);
    check(dir >= 0 && wr >= 0 && path >= 0);
    hints(dir, 0, 1, EINVAL, 0);
    hints(wr, 0, 1, EBADF, 0);
    hints(wr, 0, -1, EBADF, EINVAL);
    hints(path, 0, 1, EBADF, EBADF);
    check(close(dir) == 0);
    check(close(wr) == 0);
    check(close(path) == 0);
    check(unlink(name) == 0);

    int proc = open("/proc", O_RDONLY | O_DIRECTORY);
    check(proc >= 0);
    hints(proc, 0, 1, EINVAL, 0);
    check(close(proc) == 0);

    int ends[2];
    if (pipe(ends) != 0) {
        perror("pipe");
        return 1;
    }
    hints(ends[0], 0, 1, EINVAL, ESPIPE);
    hints(ends[1], 0, 1, EBADF, ESPIPE);
    check(close(ends[0]) == 0);
    check(close(ends[1]) == 0);
    if (!failed)
        puts("linux_readahead: PASS");
    return failed;
}
