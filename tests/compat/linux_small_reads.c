// Build statically for a Linux host or an LXE guest. No disk bandwidth test.
#define _GNU_SOURCE
#include <fcntl.h>
#include <sched.h>
#include <sys/wait.h>
#include <errno.h>
#include <sys/mount.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "SMALL_FAIL %d errno=%d\n", __LINE__, errno); exit(1); } } while (0)

static long ms(void) {
    struct timespec ts;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &ts) == 0);
    return ts.tv_sec * 1000L + ts.tv_nsec / 1000000;
}

int main(int argc, char **argv) {
    // Keep an unrelated tmpfs handle open while measuring the disk cursor.
    char mountpoint[] = "/tmp/vfs-ram-XXXXXX";
    int ram = -1;
    if (argc == 2 && !strcmp(argv[1], "--mixed")) {
        pid_t child = fork();
        CHECK(child >= 0);
        if (child) {
            int status;
            CHECK(waitpid(child, &status, 0) == child && WIFEXITED(status));
            return WEXITSTATUS(status);
        }
        CHECK(!unshare(geteuid() == 0 ? CLONE_NEWNS : CLONE_NEWUSER | CLONE_NEWNS));
        CHECK(!mount(NULL, "/", NULL, MS_SLAVE | MS_REC, NULL));
        CHECK(mkdtemp(mountpoint));
        CHECK(!mount("tmpfs", mountpoint, "tmpfs", MS_NOSUID | MS_NODEV, NULL));
        char name[64];
        snprintf(name, sizeof name, "%s/seek", mountpoint);
        ram = open(name, O_CREAT | O_RDWR, 0600);
        CHECK(ram >= 0 && write(ram, "abc", 3) == 3);
        CHECK(lseek(ram, -2, SEEK_END) == 1);
        CHECK(lseek(ram, -2, SEEK_CUR) == -1);
    }
    unsigned char src[8192], dst[4096];
    char path[] = "/tmp/vfs-small-XXXXXX";
    int writer = mkstemp(path);
    CHECK(writer >= 0);
    int fd = open(path, O_RDONLY);
    CHECK(fd >= 0);
    for (size_t i = 0; i < sizeof src; i++)
        src[i] = (i * 13 + (i >> 9)) & 255;
    // The independently opened reader must see buffered appends before close.
    CHECK(write(writer, src, 31) == 31);
    CHECK(pread(fd, dst, 64, 0) == 31 && !memcmp(dst, src, 31));
    CHECK(write(writer, src + 31, sizeof src - 31) == sizeof src - 31);
    CHECK(pread(fd, dst, sizeof dst, 4096) == sizeof dst && !memcmp(dst, src + 4096, sizeof dst));
    CHECK(close(writer) == 0);
    const int sizes[] = {64, 64, 2048, 4096};
    const int starts[] = {17, 489, 7, 0};
    for (int pass = 0; pass < 3; pass++) {
        for (int j = 0; j < 4; ++j) {
            int n = sizes[j], off = starts[j];
            long begin = ms();
            for (int i = 0; i < 500000; i++) {
                CHECK(pread(fd, dst, n, off) == n);
                CHECK(dst[0] == src[off] && dst[n - 1] == src[off + n - 1]);
            }
            printf("SMALL_PREAD %d %d %ld\n", n, off, ms() - begin);
            CHECK(!memcmp(dst, src + off, n));
            CHECK(lseek(fd, 0, SEEK_CUR) == 0);
        }
    }
    // Distinguish cursor cost and memory copying from file access. Alternate
    // between adjacent pages so a stale cache line cannot satisfy the test.
    for (int pass = 0; pass < 3; pass++) {
        for (int op = 0; op < 4; op++) {
            long begin = ms();
            for (int i = 0; i < 500000; i++) {
                int off = (i & 1) * 4096;
                if (op == 0 || op == 3)
                    CHECK(lseek(fd, off, SEEK_SET) == off);
                if (op == 0)
                    continue;
                if (op == 1) {
                    memcpy(dst, src + off, sizeof dst);
                    __asm__ volatile("" : : "m"(dst) : "memory");
                } else if (op == 2) {
                    CHECK(pread(fd, dst, sizeof dst, off) == sizeof dst);
                } else {
                    CHECK(read(fd, dst, sizeof dst) == sizeof dst);
                }
                CHECK(dst[0] == src[off] && dst[4095] == src[off + 4095]);
            }
            printf("SMALL_PAGE %d %ld\n", op, ms() - begin);
            if (op)
                CHECK(!memcmp(dst, src + 4096, sizeof dst));
        }
    }
    CHECK(close(fd) == 0 && unlink(path) == 0);
    if (ram >= 0) {
        char c;
        CHECK(lseek(ram, 0, SEEK_CUR) == 1);
        CHECK(read(ram, &c, 1) == 1 && c == 'b');
        CHECK(!close(ram) && !umount(mountpoint) && !rmdir(mountpoint));
        puts("MIXED_OK");
    }
    puts("SMALL_OK");
}
