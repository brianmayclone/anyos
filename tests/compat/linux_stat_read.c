// Run the same stat and multi-chunk read checks on Linux and LXE.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "STAT_READ_FAIL line=%d errno=%d\n", __LINE__, errno); \
    return 1; } } while (0)

enum { SIZE = 2 * 128 * 1024 + 17 };
static unsigned char expected[SIZE], actual[SIZE + 64];

int main(void) {
    char dir[] = "/tmp/stat-read-XXXXXX";
    CHECK(mkdtemp(dir));
    int base = open(dir, O_DIRECTORY | O_RDONLY);
    CHECK(base >= 0);
    int fd = openat(base, "data", O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(fd >= 0);
    for (size_t i = 0; i < SIZE; ++i)
        expected[i] = (unsigned char)((i * 13) ^ (i >> 17));
    CHECK(write(fd, expected, SIZE) == SIZE);
    CHECK(symlinkat("data", base, "link") == 0);

    struct stat st;
    struct statx sx;
    CHECK(syscall(SYS_newfstatat, base, "./link", &st, 0) == 0 && st.st_size == SIZE);
    CHECK(syscall(SYS_statx, base, "link", AT_SYMLINK_NOFOLLOW, STATX_TYPE, &sx) == 0);
    CHECK(S_ISLNK(sx.stx_mode));
    CHECK(chdir(dir) == 0);
    CHECK(syscall(SYS_newfstatat, AT_FDCWD, "", &st, 0) == -1 && errno == ENOENT);
    CHECK(syscall(SYS_newfstatat, fd, "", &st, AT_EMPTY_PATH) == 0 && st.st_size == SIZE);
    CHECK(syscall(SYS_statx, AT_FDCWD, "./link", 0, STATX_SIZE, &sx) == 0 && sx.stx_size == SIZE);
    CHECK(lseek(fd, 0, SEEK_SET) == 0);
    memset(actual, 0xab, sizeof actual);
    CHECK(read(fd, actual, sizeof actual) == SIZE);
    CHECK(!memcmp(actual, expected, SIZE) && actual[SIZE] == 0xab);
    CHECK(read(fd, actual, sizeof actual) == 0);
    CHECK(close(fd) == 0 && close(base) == 0);
    CHECK(unlink("link") == 0 && unlink("data") == 0);
    CHECK(chdir("/") == 0 && rmdir(dir) == 0);
    puts("STAT_READ_OK");
    return 0;
}
