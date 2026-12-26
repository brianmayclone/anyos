// SPDX-License-Identifier: MIT
// cc -std=gnu11 -O2 -Wall -Wextra -Werror -pthread windows_heap32_host.c
// The heap of PE32 programs on the host: contents, sizes, clearing, the
// readable memory behind a block, the walk, and several threads.
#define _GNU_SOURCE
#include <assert.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;

static void Sleep(unsigned ms) { nanosleep(&(struct timespec){0, ms * 1000000L}, NULL); }
static size_t lengths[65536];
static void *VirtualAlloc(void *at, u32 bytes, u32 kind, u32 protection) {
    assert(!at && kind == 0x3000 && protection == 4);
    // Aligned like Windows, below 4 GiB, with a hole behind it.
    static uintptr_t next = 0x10000000;
    uintptr_t base = __atomic_fetch_add(&next, ((bytes + 0xffff) & ~0xffffu) + 0x10000, __ATOMIC_RELAXED);
    assert(base + bytes < 0xf0000000u);
    void *p = mmap((void *)base, bytes, PROT_READ | PROT_WRITE,
                   MAP_ANONYMOUS | MAP_PRIVATE | MAP_FIXED_NOREPLACE | MAP_NORESERVE, -1, 0);
    assert(p == (void *)base);
    lengths[base >> 16] = bytes;
    return p;
}
static int VirtualFree(void *p, u32 bytes, u32 kind) {
    assert(!bytes && kind == 0x8000);
    return !munmap(p, lengths[(uintptr_t)p >> 16]);
}
static unsigned raw_calls;
static void *raw_alloc(u32 n) { __atomic_add_fetch(&raw_calls, 1, __ATOMIC_RELAXED); return calloc(1, n); }
static u32 raw_free(void *p) { free(p); return 1; }
static u32 raw_size(const void *p) { (void)p; return 0; }
static void *raw_next(const void *p) { (void)p; return NULL; }
#include "../../libs/libwxecore/win32/heap32.h"

enum { BLOCKS = 1500, ROUNDS = 300000 };
static void *worker(void *arg) {
    unsigned seed = 1 + (unsigned)(uintptr_t)arg;
    u8 **p = calloc(BLOCKS, sizeof *p), *mark = calloc(BLOCKS, 1);
    u32 *n = calloc(BLOCKS, sizeof *n);
    for (unsigned r = 0; r < ROUNDS; r++) {
        unsigned i = rand_r(&seed) % BLOCKS, kind = rand_r(&seed) % 100;
        u32 want = kind < 80 ? rand_r(&seed) % 600 : kind < 97 ? rand_r(&seed) % SMALL_MAX : rand_r(&seed) % MEDIUM_MAX;
        want += !want;
        if (p[i]) {
            assert(heap_size(p[i]) == n[i] && p[i][0] == mark[i] && p[i][n[i] - 1] == mark[i] && p[i][n[i] / 2] == mark[i]);
            if (rand_r(&seed) % 3) {
                assert(heap_free(p[i]));
                p[i] = NULL;
                continue;
            }
            u8 *q = heap_realloc(p[i], want);
            u32 kept = want < n[i] ? want : n[i];
            assert(q && q[0] == mark[i] && q[kept - 1] == mark[i]);
            for (u32 j = kept; j < want; j++) assert(!q[j]);
            p[i] = q;
        } else {
            p[i] = heap_alloc(want);
            assert(p[i] && !((uintptr_t)p[i] % 16));
            for (u32 j = 0; j < want; j++) assert(!p[i][j]);
        }
        n[i] = want, mark[i] = 1 + rand_r(&seed) % 255;
        memset(p[i], mark[i], want);
    }
    for (unsigned i = 0; i < BLOCKS; i++) if (p[i]) assert(heap_free(p[i]));
    free(p), free(mark), free(n);
    return NULL;
}

int main(void) {
    for (u32 n = 1; n <= SMALL_MAX; n++) {
        u32 c = size_class(n);
        assert(c < MEDIUM && class_size(c) >= n && (!c || class_size(c - 1) < n));
    }
    // Memory goes on behind every block, also behind the last of an area.
    static const u32 sizes[] = {16, 2048, 0x6314, SMALL_MAX, SMALL_MAX + 1, 100000, MEDIUM_MAX};
    for (unsigned s = 0; s < sizeof sizes / sizeof *sizes; s++)
        for (unsigned i = 0; i < 300; i++) {
            volatile u8 *p = heap_alloc(sizes[s]);
            for (u32 j = 0; j < 4096; j += 512) (void)p[sizes[s] + j];
        }
    u8 *a = heap_alloc(100);
    assert(!heap_free(a + 16) && !heap_size(a + 16) && heap_free(a) && !heap_free(a));
    a = heap_alloc(200000);
    assert(!heap_free(a + 4096) && heap_free(a) && !heap_free(a));
    pthread_t t[8];
    for (uintptr_t i = 0; i < 8; i++) pthread_create(t + i, NULL, worker, (void *)i);
    for (unsigned i = 0; i < 8; i++) pthread_join(t[i], NULL);
    // The walk finds exactly the blocks of the first part.
    unsigned found = 0;
    size_t bytes;
    for (const void *p = process_next(NULL, &bytes); p; p = process_next(p, &bytes)) {
        assert(bytes == heap_size(p));
        found++;
    }
    assert(found == 300 * sizeof sizes / sizeof *sizes && !raw_calls);
    a = heap_alloc(40), bytes = 1;
    assert(!process_next(a + 8, &bytes) && !bytes);
    u8 *m = heap_alloc(200000);
    assert(!process_next(m + 4096, &bytes) && heap_free(m) && heap_free(a));
    // Areas without a block go back, except for one of each class.
    static void *many[60000];
    for (unsigned c = 0; c < 4; c++) {
        u32 n = (u32[]){24, 1000, 30000, 300000}[c], class = n <= SMALL_MAX ? size_class(n) : MEDIUM, count = n < 2000 ? 60000 : 2000;
        for (unsigned i = 0; i < count; i++) many[i] = heap_alloc(n), assert(many[i]);
        for (unsigned i = 0; i < count; i++) assert(heap_free(many[i * 7 % count]));
        unsigned empty = 0;
        for (Area *r = classes[class].room; r; r = r->next) empty += !r->live;
        assert(empty == 1 && classes[class].empty == 1);
    }
    pool_settle();
    puts("heap32 ok");
    return 0;
}
