// SPDX-License-Identifier: MIT
// A descriptor stays usable when the file is truncated and written again
// through another one, and it never reaches the blocks of other files.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { BLOCK = 1 << 20 };
static int bad, blocks;
static char dir[64], one[96], two[96], data[BLOCK], back[BLOCK];

static void expect(const char *name, long got, long want) {
    if (got != want) { printf("%s: %ld, expected %ld (errno %d)\n", name, got, want, errno); bad = 1; }
}
static void fill(int seed) {
    for (int i = 0; i < BLOCK; i++) data[i] = (char)(i * 31 + (i >> 9) + seed);
}
static void put(int fd, int seed, const char *name) {
    fill(seed);
    for (int i = 0; i < blocks; i++) expect(name, pwrite(fd, data, BLOCK, (off_t)i * BLOCK), BLOCK);
}
static void check(int fd, int seed, const char *name) {
    fill(seed);
    for (int i = 0; i < blocks && !bad; i++) {
        expect(name, pread(fd, back, BLOCK, (off_t)i * BLOCK), BLOCK);
        expect(name, memcmp(data, back, BLOCK) != 0, 0);
    }
}

static void run(void) {
    struct stat st;
    snprintf(dir, sizeof dir, "/tmp/open-truncate-%d", getpid());
    snprintf(one, sizeof one, "%s/one", dir);
    snprintf(two, sizeof two, "%s/two", dir);
    if (mkdir(dir, 0755)) { perror("mkdir"); bad = 1; return; }

    int old = open(one, O_RDWR | O_CREAT | O_TRUNC, 0644);
    put(old, 1, "first write");
    int new = open(one, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    expect("fstat", fstat(old, &st), 0);
    expect("size after O_TRUNC", st.st_size, 0);
    expect("read after O_TRUNC", pread(old, back, BLOCK, 0), 0);

    // The other file can now get the blocks that were freed.
    int other = open(two, O_RDWR | O_CREAT | O_TRUNC, 0644);
    put(other, 2, "other file");
    put(new, 3, "second write");
    close(new);
    check(old, 3, "read through the first descriptor");
    put(old, 4, "write through the first descriptor");
    check(old, 4, "read again");
    check(other, 2, "other file unchanged");

    expect("unlink while open", unlink(one), 0);
    expect("gone", stat(one, &st), -1);
    check(old, 4, "read after unlink");
    put(old, 5, "write after unlink");
    check(old, 5, "read back after unlink");
    expect("fstat after unlink", fstat(old, &st), 0);
    expect("links after unlink", st.st_nlink, 0);
    close(old);
    check(other, 2, "other file still unchanged");
    close(other);
    expect("unlink", unlink(two), 0);
    expect("rmdir", rmdir(dir), 0);
}

int main(int argc, char **argv) {
    // The second size is too large to be kept in memory after unlink.
    int sizes[] = {2, 24, argc > 1 ? atoi(argv[1]) : 0};
    for (int i = 0; i < 3 && sizes[i] && !bad; i++) {
        blocks = sizes[i];
        run();
    }
    puts(bad ? "linux-open-truncate: FAIL" : "linux-open-truncate: PASS");
    return bad;
}
