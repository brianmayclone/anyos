// SPDX-License-Identifier: MIT
// cc -std=c11 -O2 -Wall -Wextra -Werror -Wno-unused-parameter windows_heap_pool_host.c
// Model Win64 reserve and commit separately. Any record access before
// commitment faults, even if a flat malloc-backed test would succeed.
#define _GNU_SOURCE
#include <assert.h>
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>
typedef uint32_t u32;
#define DISPATCH_IMPORT
#define CRT
static void Sleep(unsigned ms) { assert(0); }
#include "../../libs/libwxecore/win32/process_heap.h"

static size_t reserved;
static size_t committed;
static unsigned fallback, fail;
void *VirtualAlloc(void *address, size_t size, u32 mode, u32 protection) {
    assert(protection == 4 && size);
    if (mode == 0x2000) {
        assert(!address);
        reserved = size;
        void *base = mmap(NULL, size, PROT_NONE, MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
        assert(base != MAP_FAILED);
        return base;
    }
    assert(mode == 0x1000 && !((uintptr_t)address % 4096));
    if (fail && !--fail) return NULL;
    assert(!mprotect(address, size, PROT_READ | PROT_WRITE));
    committed += (size + 4095) & ~(size_t)4095;
    return address;
}

int VirtualFree(void *p, size_t n, u32 f) { assert(0); }
void *WxeRawAlloc(size_t n) { ++fallback; return NULL; }
size_t WxeRawSize(const void *p) { assert(0); }
size_t WxeRawFree(void *p) { assert(0); }
void *WxeRawRealloc(void *p, size_t n) { assert(0); }

int main(void) {
    unsigned char *p = PoolAlloc(32);
    assert(p && committed == CHUNK + 8192);
    assert(!PoolSize(p + 1024 * 32));
    assert(!PoolFree(p + 1024 * 32));
    for (unsigned i = 1; i < 1024; ++i) assert(PoolAlloc(32) == p + i * 32);
    fail = 1;
    assert(!PoolAlloc(32) && fallback == 1);
    assert(!PoolSize(p + 1024 * 32));
    assert(PoolAlloc(32) == p + 1024 * 32);
    fail = 2;
    assert(!PoolAlloc(16384) && fallback == 2);
    unsigned char *last = NULL;
    for (unsigned i = 0; i <= 4096; ++i) {
        last = PoolAlloc(16384);
        assert(last && PoolSize(last) == 16384);
    }
    assert(fallback == 2);
    last[15000] = 123;
    assert(PoolFree(last) && !PoolFree(last));
    assert(PoolAlloc(16384) == last && !last[15000]);
    assert(arenas[1] && !arenas[2]);
    for (unsigned i = 0; i < 2; ++i) assert(!munmap(arenas[i], reserved));
}
