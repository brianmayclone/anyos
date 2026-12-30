// Sweep fixed working sets in the same directory. Only the lookups are timed.
// cc -O2 -static linux_file_sweep.c -o sweep && ./sweep
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

enum { FILES = 1024, CALLS = 4096, ROUNDS = 5 };
static char names[FILES][96];
static ino_t original;

static uint64_t now(void) {
    struct timespec t;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return t.tv_sec * 1000000000ULL + t.tv_nsec;
}

static void sweep(int size, int linked, int opening) {
    uint64_t samples[ROUNDS];
    for (int r = -1; r < ROUNDS; r++) {
        uint64_t start = now();
        for (int i = 0; i < CALLS; i++) {
            int k = i % size;
            if (opening) {
                int fd = open(names[k], O_RDONLY);
                CHECK(fd >= 0 && close(fd) == 0);
            } else {
                struct stat s;
                CHECK(stat(names[k], &s) == 0 && s.st_size == 256);
                CHECK(s.st_nlink == (nlink_t)(1 + (linked && k == 0)));
                if (k == 0) CHECK(s.st_ino == original);
            }
        }
        uint64_t elapsed = now() - start;
        if (r < 0) continue;
        int j = r;
        while (j > 0 && samples[j - 1] > elapsed) {
            samples[j] = samples[j - 1];
            j--;
        }
        samples[j] = elapsed;
    }
    printf("SWEEP %s %d linked=%d ns %llu %llu %llu\n", opening ? "open_close" : "stat",
           size, linked, (unsigned long long)samples[ROUNDS / 2] / CALLS,
           (unsigned long long)samples[0] / CALLS, (unsigned long long)samples[ROUNDS - 1] / CALLS);
}

int main(void) {
    char dir[] = "/var/tmp/sweep.XXXXXX";
    CHECK(mkdtemp(dir) && chdir(dir) == 0 && mkdir("data", 0700) == 0);
    char bytes[256] = {0};
    for (int i = 0; i < FILES; i++) {
        snprintf(names[i], sizeof names[i], "%s/data/file%04d", dir, i);
        int fd = open(names[i], O_CREAT | O_EXCL | O_WRONLY, 0600);
        CHECK(fd >= 0 && write(fd, bytes, sizeof bytes) == sizeof bytes && close(fd) == 0);
    }
    for (int linked = 0; linked <= 1; linked++) {
        if (linked) CHECK(link(names[0], "alias") == 0);
        struct stat s;
        CHECK(stat(names[0], &s) == 0);
        original = s.st_ino;
        if (linked) {
            struct stat alias;
            CHECK(stat("alias", &alias) == 0 && alias.st_dev == s.st_dev &&
                  alias.st_ino == original && alias.st_nlink == 2);
        }
        const int sizes[] = {64, 256, 512, FILES};
        for (size_t i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
            sweep(sizes[i], linked, 0);
            sweep(sizes[i], linked, 1);
        }
    }
    CHECK(unlink("alias") == 0);
    for (int i = 0; i < FILES; i++) CHECK(unlink(names[i]) == 0);
    CHECK(rmdir("data") == 0 && chdir("/") == 0 && rmdir(dir) == 0);
    puts("linux_file_sweep: PASS");
}
