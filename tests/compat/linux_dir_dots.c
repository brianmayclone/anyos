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
    CHECK(!unlinkat(fd, "f", 0) && !close(fd) && !rmdir(dir));
    puts("linux_dir_dots OK");
    return 0;
}
