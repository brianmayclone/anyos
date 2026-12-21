// Build with cc -static -O2. Run inside a fresh LXE test overlay.
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static long long millis(void) {
    struct timespec ts;
    assert(clock_gettime(CLOCK_MONOTONIC, &ts) == 0);
    return ts.tv_sec * 1000LL + ts.tv_nsec / 1000000;
}

int main(int argc, char **argv) {
    struct stat st;
    if (argc == 2 && !strcmp(argv[1], "mount")) {
        if (stat("/mnt/marker", &st) == 0) {
            assert(S_ISREG(st.st_mode) && st.st_size != 0);
            puts("MOUNT_PRESENT");
        } else {
            assert(errno == ENOENT);
            puts("MOUNT_MISSING");
        }
        return 0;
    }
    char path[128];
    assert(mkdir("/tmp/cacheprobe", 0700) == 0);
    for (int i = 0; i < 80; i++) {
        snprintf(path, sizeof(path), "/tmp/cacheprobe/f%d", i);
        assert(stat(path, &st) < 0 && errno == ENOENT);
        int fd = open(path, O_CREAT | O_EXCL | O_RDWR, 0600);
        assert(fd >= 0);
        assert(close(fd) == 0);
        assert(stat(path, &st) == 0 && S_ISREG(st.st_mode));
    }
    assert(symlink("f1", "/tmp/cacheprobe/link") == 0);
    assert(stat("/tmp/cacheprobe/link", &st) == 0 && S_ISREG(st.st_mode));
    assert(lstat("/tmp/cacheprobe/link", &st) == 0 && S_ISLNK(st.st_mode));
    for (int pass = 0; pass < 3; pass++) {
        long long start = millis();
        for (int i = 0; i < 4096; i++) {
            snprintf(path, sizeof(path), "/tmp/cacheprobe/f%d", i % 80);
            assert(stat(path, &st) == 0 && S_ISREG(st.st_mode));
            snprintf(path, sizeof(path), "/usr/share/doc/missing%d/leaf", i % 384);
            assert(stat(path, &st) < 0 && errno == ENOENT);
        }
        printf("path probe %lld ms\n", millis() - start);
    }
    assert(unlink("/tmp/cacheprobe/link") == 0);
    for (int i = 0; i < 80; i++) {
        snprintf(path, sizeof(path), "/tmp/cacheprobe/f%d", i);
        assert(unlink(path) == 0);
        assert(stat(path, &st) < 0 && errno == ENOENT);
    }
    assert(rmdir("/tmp/cacheprobe") == 0);
    puts("path probe passed");
}
