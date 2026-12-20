// Fixed aggregate work. One file, independent descriptors, resident 4 KiB pages.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
#include <sched.h>
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "PARALLEL_FAIL %d\n", __LINE__); _exit(1); } } while (0)
enum { PAGE_BYTES = 4096, BATCH = 4096, BATCHES = 128, MAX_READERS = 4 };
struct results {
    int ready[MAX_READERS], start;
    uint64_t finish[MAX_READERS], elapsed[BATCHES];
};
static uint64_t now(void) {
    struct timespec ts;
    CHECK(!clock_gettime(CLOCK_MONOTONIC, &ts));
    return (uint64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
}
static void await(int *flag) {
    uint64_t deadline = now() + 15000000000ULL;
    while (!__atomic_load_n(flag, __ATOMIC_ACQUIRE)) {
        CHECK(now() < deadline);
        sched_yield();
    }
}
static void reader(const char *path, struct results *r, int id, int n) {
    int fd = open(path, O_RDONLY);
    unsigned char buf[PAGE_BYTES] __attribute__((aligned(4096)));
    CHECK(fd >= 0);
    CHECK(pread(fd, buf, sizeof buf, 0) == sizeof buf);
    __atomic_store_n(&r->ready[id], 1, __ATOMIC_RELEASE);
    await(&r->start);
    for (int j = id; j < BATCHES; j += n) {
        uint64_t begin = now();
        for (int i = 0; i < BATCH; i++) {
            int page = (i + id) & 1;
            CHECK(pread(fd, buf, sizeof buf, page * PAGE_BYTES) == sizeof buf);
            CHECK(buf[0] == 17 + page && buf[PAGE_BYTES - 1] == 17 + page);
        }
        r->elapsed[j] = now() - begin;
    }
    r->finish[id] = now();
    CHECK(lseek(fd, 0, SEEK_CUR) == 0 && !close(fd));
    _exit(0);
}
static int cmp(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return (x > y) - (x < y);
}
int main(void) {
    char path[] = "/tmp/vfs-parallel-XXXXXX";
    int fd = mkstemp(path);
    unsigned char buf[PAGE_BYTES];
    CHECK(fd >= 0);
    for (int i = 0; i < 2; i++) {
        memset(buf, 17 + i, sizeof buf);
        CHECK(write(fd, buf, sizeof buf) == sizeof buf);
    }
    CHECK(!fsync(fd) && !close(fd));
    struct results *r = mmap(NULL, sizeof *r, PROT_READ | PROT_WRITE,
                             MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    CHECK(r != MAP_FAILED);
    for (int pass = 0; pass < 3; pass++) {
        for (int n = 1; n <= MAX_READERS; n *= 2) {
            memset(r, 0, sizeof *r);
            pid_t pid[MAX_READERS];
            for (int i = 0; i < n; i++) {
                pid[i] = fork();
                CHECK(pid[i] >= 0);
                if (!pid[i]) reader(path, r, i, n);
            }
            for (int i = 0; i < n; i++) await(&r->ready[i]);
            uint64_t start = now(), end = start;
            __atomic_store_n(&r->start, 1, __ATOMIC_RELEASE);
            for (int i = 0; i < n; i++) {
                int status;
                CHECK(waitpid(pid[i], &status, 0) == pid[i] && WIFEXITED(status) && !WEXITSTATUS(status));
                CHECK(r->finish[i] >= start);
                if (r->finish[i] > end) end = r->finish[i];
            }
            qsort(r->elapsed, BATCHES, sizeof(uint64_t), cmp);
            printf("PARALLEL readers=%d total_us=%lu batch_p95_us=%lu\n", n,
                   (unsigned long)((end-start)/1000),
                   (unsigned long)(r->elapsed[(BATCHES*95+99)/100-1]/1000));
            fflush(stdout);
        }
    }
    CHECK(!munmap(r, sizeof *r) && !unlink(path));
    puts("PARALLEL_OK");
}
