// Access distinct pages in newly faulted page tables from multiple CPUs.
// Each 2 MiB span needs a fresh PT. Recycle nonzero frames between rounds.
#define _GNU_SOURCE
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

enum { THREADS = 4, SPANS = 32, STRIDE = 2 << 20, PAGESIZE = 4096 };
static pthread_barrier_t start;
static unsigned rounds;
static volatile uint64_t *base;

static void *touch(void *arg) {
    unsigned lane = (uintptr_t)arg;
    for (unsigned r = 0; r < rounds; ++r) {
        pthread_barrier_wait(&start);
        for (unsigned i = 0; i < SPANS; ++i) {
            unsigned offset = i * STRIDE + (500 + lane) * PAGESIZE;
            volatile uint64_t *word = base + offset / sizeof(*word);
            uint64_t stamp = UINT64_MAX - ((r * SPANS + i) * THREADS + lane);
            // Some first accesses are stores, as in pthread stack/TLS
            // initialization. Other lanes check the zero-fill guarantee.
            if ((lane & 1) && *word != 0)
                _exit(10);
            *word = stamp;
            if (*word != stamp)
                _exit(11);
        }
        pthread_barrier_wait(&start);
    }
    return NULL;
}

int main(int argc, char **argv) {
    rounds = argc == 2 ? atoi(argv[1]) : 16;
    pthread_t workers[THREADS];
    if (pthread_barrier_init(&start, NULL, THREADS + 1))
        return 2;
    for (unsigned i = 0; i < THREADS; ++i)
        if (pthread_create(&workers[i], NULL, touch, (void *)(uintptr_t)i))
            return 3;
    const size_t size = (SPANS + 1) * STRIDE;
    for (unsigned r = 0; r < rounds; ++r) {
        void *fill = mmap(NULL, 256 * PAGESIZE, PROT_READ | PROT_WRITE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (fill == MAP_FAILED)
            return 4;
        memset(fill, 0xff, 256 * PAGESIZE);
        if (munmap(fill, 256 * PAGESIZE))
            return 5;
        void *p = mmap(NULL, size, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        if (p == MAP_FAILED || mprotect(p, size, PROT_READ | PROT_WRITE))
            return 6;
        base = (void *)(((uintptr_t)p + STRIDE - 1) & ~((uintptr_t)STRIDE - 1));
        pthread_barrier_wait(&start);
        pthread_barrier_wait(&start);
        for (unsigned i = 0; i < SPANS; ++i)
            for (unsigned lane = 0; lane < THREADS; ++lane) {
                unsigned offset = i * STRIDE + (500 + lane) * PAGESIZE;
                uint64_t stamp = UINT64_MAX - ((r * SPANS + i) * THREADS + lane);
                if (base[offset / sizeof(*base)] != stamp)
                    return 7;
            }
        if (munmap(p, size))
            return 8;
    }
    for (unsigned i = 0; i < THREADS; ++i)
        if (pthread_join(workers[i], NULL))
            return 9;
    printf("PT_WALK_OK rounds=%u\n", rounds);
    return 0;
}
