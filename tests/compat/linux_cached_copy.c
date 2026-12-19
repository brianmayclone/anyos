// Short cached reads across a page boundary, including a private CoW mapping.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "COPY_FAIL line=%d errno=%d\n", __LINE__, errno); _exit(1); } } while (0)
int main(void) {
    char path[] = "/tmp/cached-copy-XXXXXX";
    unsigned char src[8192], check[4096];
    for (size_t i = 0; i < sizeof src; ++i)
        src[i] = (unsigned char)(i * 13 + (i >> 8));
    int fd = mkstemp(path);
    CHECK(fd >= 0 && write(fd, src, sizeof src) == sizeof src);
    CHECK(close(fd) == 0);
    fd = open(path, O_RDONLY);
    CHECK(fd >= 0 && pread(fd, check, sizeof check, 511) == sizeof check);
    CHECK(!memcmp(check, src + 511, sizeof check));
    unsigned char *p = mmap(NULL, 8192, PROT_READ | PROT_WRITE,
                            MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p != MAP_FAILED);
    memset(p, 0xa5, 8192);
    unsigned char *dst = p + 2048;
    CHECK(mprotect(p + 4096, 4096, PROT_READ) == 0);
    ssize_t n = pread(fd, dst, 4096, 511);
    CHECK((n == -1 && errno == EFAULT) || (n == 2048 && !memcmp(dst, src + 511, 2048)));
    CHECK(p[4096] == 0xa5 && p[6143] == 0xa5);
    CHECK(pread(fd, dst, 4096, 8192 - 1024) == 1024);
    CHECK(!memcmp(dst, src + 8192 - 1024, 1024));
    CHECK(mprotect(p + 4096, 4096, PROT_READ | PROT_WRITE) == 0);
    memset(p, 0xa5, 8192);
    int pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        CHECK(pread(fd, dst, 4096, 511) == 4096);
        CHECK(!memcmp(dst, src + 511, 4096));
        _exit(0);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status));
    for (unsigned i = 0; i < 8192; ++i)
        CHECK(p[i] == 0xa5);
    CHECK(lseek(fd, 0, SEEK_CUR) == 0);
    CHECK(read(fd, dst, 4096) == 4096 && !memcmp(dst, src, 4096));
    CHECK(p[2047] == 0xa5 && p[6144] == 0xa5);
    CHECK(lseek(fd, 0, SEEK_CUR) == 4096);
    CHECK(!munmap(p, 8192) && !close(fd) && !unlink(path));
    puts("COPY_OK");
}
