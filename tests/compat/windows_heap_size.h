// SPDX-License-Identifier: MIT
// Verify native block lengths, not page-aligned reservation sizes.
#pragma once
#include <stdint.h>
#include <stddef.h>
__declspec(dllimport) void *malloc(size_t);
__declspec(dllimport) void *realloc(void *, size_t);
__declspec(dllimport) void free(void *);
__declspec(dllimport) size_t _msize(void *);
__declspec(dllimport) uintptr_t __stdcall GetProcessHeap(void);
__declspec(dllimport) void *__stdcall HeapAlloc(uintptr_t, unsigned, size_t);
__declspec(dllimport) void *__stdcall HeapReAlloc(uintptr_t, unsigned, void *, size_t);
__declspec(dllimport) size_t __stdcall HeapSize(uintptr_t, unsigned, const void *);
__declspec(dllimport) int __stdcall HeapFree(uintptr_t, unsigned, void *);

#ifdef _WIN64
// Free allocations from another thread and mix the CRT and Win32 routes.
static unsigned release_slots(void *data) {
    unsigned char **blocks = data;
    for (unsigned i = 0; i < 2048; ++i) {
        size_t size = 1 + i;
        if (_msize(blocks[i]) != size || blocks[i][size - 1] != (unsigned char)i)
            return 1;
        if (i & 1)
            free(blocks[i]);
        else if (!HeapFree(GetProcessHeap(), 0, blocks[i]))
            return 2;
    }
    return 0;
}

// Start several workers in the same bin, including a lower-priority owner.
__declspec(dllimport) int __stdcall SetThreadPriority(uintptr_t, int);
static unsigned contend_for_bin(void *start) {
    if (WaitForSingleObject((uintptr_t)start, 5000))
        return 1;
    for (unsigned i = 0; i < 8192; ++i) {
        size_t n = 33 + i % 32;
        unsigned char *p = malloc(n);
        if (!p || p[n - 1] || _msize(p) != n)
            return 2;
        p[n - 1] = 123;
        free(p);
    }
    return 0;
}

static int test_heap_contention(void) {
    uintptr_t threads[6];
    uintptr_t start = CreateEventExW(NULL, NULL, 1, 0x100002);
    if (!start)
        return 2949;
    for (unsigned i = 0; i < 6; ++i) {
        unsigned id;
        threads[i] = CreateThread(NULL, 0, contend_for_bin, (void *)start, 0, &id);
        if (!threads[i] || !SetThreadPriority(threads[i], i & 1 ? 1 : -1))
            return 2950;
    }
    if (!SetEvent(start))
        return 2951;
    for (unsigned i = 0; i < 6; ++i) {
        unsigned code;
        if (WaitForSingleObject(threads[i], 10000) || !GetExitCodeThread(threads[i], &code) ||
            code || !CloseHandle(threads[i]))
            return 2952;
    }
    return CloseHandle(start) ? 0 : 2953;
}

static int test_process_heap(uintptr_t heap) {
    static unsigned char *blocks[2048];
    for (unsigned i = 0; i < 2048; ++i) {
        size_t size = 1 + i;
        blocks[i] = i & 1 ? HeapAlloc(heap, 8, size) : malloc(size);
        if (!blocks[i] || ((uintptr_t)blocks[i] & 15) ||
            HeapSize(heap, 0, blocks[i]) != size || blocks[i][size - 1])
            return 2941;
        blocks[i][size - 1] = (unsigned char)i;
    }
    unsigned id, code;
    uintptr_t thread = CreateThread(NULL, 0, release_slots, blocks, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) ||
        !GetExitCodeThread(thread, &code) || code || !CloseHandle(thread))
        return 2942;
    uintptr_t nt = (uintptr_t)LoadLibraryA("ntdll.dll");
    void *(*alloc)(uintptr_t, unsigned, size_t) = GetProcAddress(nt, "RtlAllocateHeap");
    int (*release)(uintptr_t, unsigned, void *) = GetProcAddress(nt, "RtlFreeHeap");
    if (!alloc || !release)
        return 2943;
    unsigned char *p = alloc(heap, 8, 63);
    if (!p || p[62] || HeapSize(heap, 0, p + 16) != SIZE_MAX)
        return 2944;
    p[62] = 123;
    if (realloc(p, SIZE_MAX) || _msize(p) != 63 || p[62] != 123)
        return 2945;
    p = HeapReAlloc(heap, 8, p, 2049);
    if (!p || p[62] != 123 || p[2048] || _msize(p) != 2049)
        return 2946;
    if (!release(heap, 0, p))
        return 2947;
    p = malloc(35);
    if (!p || !release(heap, 0, p) || HeapSize(heap, 0, p) != SIZE_MAX)
        return 2948;
    // Exercise both ends of each new page class, three-page requests
    // and the first allocation above the pool. Reuse must zero all bytes.
    static const unsigned sizes[] = {2049, 4096, 4097, 8192, 8193, 12288, 12289, 16384, 16385};
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; ++i) {
        size_t n = sizes[i];
        p = HeapAlloc(heap, 8, n);
        if (!p || ((uintptr_t)p & 15) || _msize(p) != n)
            return 3954;
        for (size_t j = 0; j < n; ++j) p[j] = 123;
        free(p);
        p = HeapAlloc(heap, 8, n);
        if (!p || HeapSize(heap, 0, p) != n)
            return 3955;
        for (size_t j = 0; j < n; ++j)
            if (p[j]) return 3956;
        p[n - 1] = 77;
        p = realloc(p, n + 1);
        if (!p || p[n - 1] != 77 || HeapSize(heap, 0, p) != n + 1 || !HeapFree(heap, 0, p))
            return 3957;
    }
    // Keep enough four-page blocks live to cross commitment boundaries
    // and several pages of slot records. Verify the original data after growth.
    for (unsigned i = 0; i <= 1024; ++i) {
        blocks[i] = malloc(16384);
        if (!blocks[i] || blocks[i][16383] || _msize(blocks[i]) != 16384)
            return 3958;
        blocks[i][16383] = (unsigned char)(i + 1);
    }
    for (unsigned i = 0; i <= 1024; ++i) {
        if (blocks[i][16383] != (unsigned char)(i + 1) || !HeapFree(heap, 0, blocks[i]))
            return 3959;
    }
    return test_heap_contention();
}
#endif

static int test_heap_size(void) {
    uintptr_t heap = GetProcessHeap();
#ifdef _WIN64
    int rc = test_process_heap(heap);
    if (rc) return rc;
    static const char *const routes[] = {
        "kernel32.dll", "kernelbase.dll", "api-ms-win-core-heap-l1-1-0.dll"
    };
    for (unsigned i = 0; i < 3; ++i) {
        int (*policy)(uintptr_t, unsigned, const unsigned *, size_t) =
            GetProcAddress(LoadLibraryA(routes[i]), "HeapSetInformation");
        unsigned mode = 2;
        if (!policy || !policy(heap, 0, &mode, sizeof mode))
            return 2411;
        if (policy(heap, 0, &mode, 1) || GetLastError() != 87 ||
            policy(heap, 0, &mode, (1ull << 32) + 4) || GetLastError() != 87 ||
            policy(heap, 0, NULL, 4) || GetLastError() != 87)
            return 2412;
        if (policy(heap | (1ull << 32), 0, &mode, 4) || GetLastError() != 6 ||
            !policy(0, 1, NULL, 0) || policy(0, 1, &mode, 4) || GetLastError() != 87)
            return 2413;
        mode = 1;
        if (policy(heap, 0, &mode, 4) || GetLastError() != 87)
            return 2414;
    }
#endif
    unsigned char *block = malloc(4081);
    if (!block || _msize(block) != 4081 || HeapSize(heap, 1, block) != 4081)
        return 2331;
    block[0] = 15;
    block[47] = 23;
    block[48] = 51;
    block[4080] = 87;
    block = realloc(block, 48);
    if (!block || _msize(block) != 48 || block[0] != 15 || block[47] != 23)
        return 3961; // 2332 identifies GetThreadTimes in the Win64 suite.
#ifdef _WIN64
    block = HeapReAlloc(heap, 8, block, 4096);
    if (!block || _msize(block) != 4096 || block[0] != 15 || block[47] != 23 ||
        block[48] || block[4080] || block[4095])
        return 3960;
#endif
    free(block);
    block = HeapAlloc(heap, 0, 27);
    if (!block || HeapSize(heap, 0, block) != 27 ||
        HeapSize(0, 0, block) != SIZE_MAX || HeapSize(heap, 2, block) != SIZE_MAX ||
        HeapSize(heap, 0, NULL) != SIZE_MAX || HeapSize(heap, 0, block + 1) != SIZE_MAX)
        return 2333;
#ifdef _WIN64
    unsigned (*disown)(uintptr_t, void *) =
        GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlDisownModuleHeapAllocation");
    block[26] = 51;
    if (!disown || disown(heap, block) || HeapSize(heap, 0, block) != 27 || block[26] != 51)
        return 2415;
#endif
    block = HeapReAlloc(heap, 0, block, 8195);
    if (!block || HeapSize(heap, 0, block) != 8195 || _msize(block) != 8195 ||
        !HeapFree(heap, 0, block))
        return 2334;
    // More live allocations than fit on one page. Release alternate
    // slots and verify their reuse cannot corrupt a live neighbor.
    unsigned char *slots[257];
    unsigned shared = 0;
    for (unsigned i = 0; i < 257; ++i) {
        slots[i] = HeapAlloc(heap, 8, 113);
        if (!slots[i] || ((uintptr_t)slots[i] & 15) || HeapSize(heap, 0, slots[i]) != 113)
            return 2336;
        if (i && (uintptr_t)slots[i] / 4096 == (uintptr_t)slots[i-1] / 4096)
            ++shared;
        slots[i][112] = (unsigned char)(i + 1);
    }
    if (!shared)
        return 2337;
    for (unsigned i = 0; i < 257; i += 2)
        HeapFree(heap, 0, slots[i]);
    for (unsigned i = 0; i < 257; i += 2) {
        slots[i] = HeapAlloc(heap, 8, 125);
        if (!slots[i] || slots[i][112] || _msize(slots[i]) != 125)
            return 2338;
    }
    for (unsigned i = 0; i < 257; ++i) {
        if ((i & 1) && slots[i][112] != (unsigned char)(i + 1))
            return 2339;
        if (!HeapFree(heap, 0, slots[i]))
            return 2340;
    }
    *_errno() = 0;
    if (_msize(NULL) != SIZE_MAX || *_errno() != 22)
        return 2335;
    return 0;
}
