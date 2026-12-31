// SPDX-License-Identifier: MIT
// Both Linux directory ABIs must include dot entries across short reads.
#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s at %d\n", #x, __LINE__); return 1; } } while (0)

static int enumerate(int fd, int api) {
    unsigned seen = 0;
    for (;;) {
        unsigned char buf[24];
        long n = syscall(api, fd, buf, sizeof buf);
        if (!n) break;
        CHECK(n == sizeof buf);
        char *name = (char *)buf + (api == SYS_getdents ? 18 : 19);
        unsigned type = buf[api == SYS_getdents ? n - 1 : 18];
        struct stat st;
        ino_t ino;
        memcpy(&ino, buf, sizeof ino);
        CHECK(fstatat(fd, name, &st, 0) == 0 && ino == st.st_ino);
        unsigned bit = !strcmp(name, ".") ? 1 : !strcmp(name, "..") ? 2 : !strcmp(name, "f") ? 4 : 0;
        CHECK(bit && !(seen & bit));
        CHECK(type == (bit == 4 ? DT_REG : DT_DIR));
        seen |= bit;
    }
    CHECK(seen == 7);
    return 0;
}

// Several names share a single syscall, including a multibyte name and a
// name long enough to grow the buffer used for constructing inode paths.
static const char *names[] = {".", "..", "f", "über", "a-much-longer-file-name-than-the-others", "z"};

static int batch(int fd, int api) {
    unsigned char buf[1024];
    CHECK(lseek(fd, 0, SEEK_SET) == 0);
    long n = syscall(api, fd, buf, sizeof buf);
    CHECK(n > 0 && (size_t)n <= sizeof buf);
    unsigned seen = 0;
    for (long pos = 0; pos < n;) {
        unsigned short len;
        ino_t ino;
        CHECK(n - pos >= 24);
        memcpy(&len, buf + pos + 16, sizeof len);
        CHECK(len >= 24 && len <= n - pos);
        memcpy(&ino, buf + pos, sizeof ino);
        const char *name = (char *)buf + pos + (api == SYS_getdents ? 18 : 19);
        CHECK(memchr(name, 0, len - 19));
        size_t i = 0;
        while (i < sizeof names / sizeof names[0] && strcmp(names[i], name)) i++;
        CHECK(i < sizeof names / sizeof names[0] && !(seen & (1u << i)));
        seen |= 1u << i;
        struct stat st;
        CHECK(fstatat(fd, name, &st, 0) == 0 && ino == st.st_ino);
        pos += len;
    }
    CHECK(seen == (1u << (sizeof names / sizeof names[0])) - 1);
    CHECK(syscall(api, fd, buf, sizeof buf) == 0);
    return 0;
}

int main(void) {
    char dir[] = "/tmp/dots-XXXXXX";
    CHECK(mkdtemp(dir));
    int fd = open(dir, O_RDONLY | O_DIRECTORY);
    CHECK(fd >= 0);
    int f = openat(fd, "f", O_CREAT | O_WRONLY, 0600);
    CHECK(f >= 0 && !close(f));
    CHECK(!enumerate(fd, SYS_getdents64));
    CHECK(lseek(fd, 0, SEEK_SET) == 0);
    CHECK(!enumerate(fd, SYS_getdents));
    for (size_t i = 3; i < sizeof names / sizeof names[0]; i++) {
        f = openat(fd, names[i], O_CREAT | O_EXCL | O_WRONLY, 0600);
        CHECK(f >= 0 && !close(f));
    }
    CHECK(!batch(fd, SYS_getdents64));
    CHECK(!batch(fd, SYS_getdents));
    for (size_t i = 2; i < sizeof names / sizeof names[0]; i++) CHECK(!unlinkat(fd, names[i], 0));
    CHECK(!close(fd) && !rmdir(dir));
    puts("linux_dir_dots OK");
    return 0;
}
