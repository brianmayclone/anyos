// SPDX-License-Identifier: MIT
// The heap service returns zero for invalid blocks. Valid allocations,
// including malloc(0), have at least one usable byte under WXE.
#include "dispatcher.h"
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT int *_errno(void);
#ifdef _M_IX86
size_t wxe_private_size(uintptr_t handle, const void *p);
static size_t WxeHeapSize(const void *p) { return wxe_call(0x203, U(p), 0, 0, 0); }
#else
DISPATCH_IMPORT size_t WxeHeapSize(const void *);
#define CRT __declspec(dllexport)
#define PRIVATE_HEAPS
typedef uint8_t u8;
CRT void *PoolAlloc(size_t);
CRT void *PoolRealloc(void *, size_t);
CRT void *PoolCalloc(size_t, size_t);
CRT size_t PoolFree(void *);
#define calloc PoolCalloc
#define realloc PoolRealloc
#define free PoolFree
#include "private_heap.h"
#undef calloc
#undef realloc
#undef free
static int is_private(uintptr_t heap) {
    if (heap <= UINT16_MAX || !__atomic_load_n(&heaps, __ATOMIC_ACQUIRE)) return 0;
    lock_heaps();
    int found = *find_heap(heap) != NULL;
    unlock_heaps();
    return found;
}
#include "process_heap.h"

// Application Verifier bookkeeping only. WXE has no module leak tracker
// and its heap allocations already survive DLL unload. The documented
// behavior without Verifier is STATUS_SUCCESS with no allocation changes.
u32 WIN(RtlDisownModuleHeapAllocation, 8)
RtlDisownModuleHeapAllocation(uintptr_t heap, void *allocation) {
    (void)heap;
    (void)allocation;
    return 0;
}

int WIN(HeapSetInformation, 16) HeapSetInformation(uintptr_t heap, u32 cls,
                                                 const u32 *info, size_t length) {
    // HeapEnableTerminationOnCorruption counts for every heap.
    if (cls == 1 && !info && !length) {
        __atomic_store_n(&heap_strict, 1, __ATOMIC_RELAXED);
        return 1;
    }
    if (heap && heap != GetProcessHeap()) {
        SetLastError(6);
        return 0;
    }
    // The WXE process allocator already pools small blocks by size class.
    if (cls == 0 && heap && info && length == sizeof *info && *info == 2)
        return 1;
    SetLastError(87);
    return 0;
}
#endif

CRT size_t _msize(void *p) {
    size_t size = WxeHeapSize(p);
    if (!size) {
        *_errno() = 22;
        return SIZE_MAX;
    }
    return size;
}

size_t WIN(HeapSize, 12) HeapSize(uintptr_t heap, u32 flags, const void *p) {
    if (heap != GetProcessHeap() && !(flags & ~1u)) {
        size_t n = wxe_private_size(heap, p);
        if (n)
            return n;
    }
    if (heap == GetProcessHeap() && !(flags & ~1u)) {
        size_t size = WxeHeapSize(p);
        if (size)
            return size;
    }
    SetLastError(87);
    return SIZE_MAX;
}

// COM task allocator. Its process-lifetime reference keeps the singleton
// alive across CoUninitialize and allocations made by other COM clients.
DISPATCH_IMPORT void *malloc(size_t);
DISPATCH_IMPORT void *realloc(void *, size_t);
DISPATCH_IMPORT void free(void *);
typedef struct {
    const void *const *vt;
    u32 refs;
} TaskAllocator;

static u32 __stdcall task_add(TaskAllocator *self) {
    return __atomic_add_fetch(&self->refs, 1, __ATOMIC_RELAXED);
}
static u32 __stdcall task_release(TaskAllocator *self) {
    u32 count = __atomic_load_n(&self->refs, __ATOMIC_RELAXED);
    while (count > 1 && !__atomic_compare_exchange_n(&self->refs, &count, count - 1, 0,
                                                       __ATOMIC_RELAXED, __ATOMIC_RELAXED)) {}
    return count > 1 ? count - 1 : 1;
}
static u32 __stdcall task_query(TaskAllocator *self, const uint8_t *iid, void **out) {
    if (!out)
        return 0x80004003;
    *out = NULL;
    if (!iid)
        return 0x80070057;
    // IID_IUnknown and IID_IMalloc share the standard COM base GUID.
    if (iid[0] != 0 && iid[0] != 2)
        return 0x80004002;
    for (unsigned i = 1; i < 16; ++i)
        if (iid[i] != (i == 8 ? 0xc0 : i == 15 ? 0x46 : 0))
            return 0x80004002;
    task_add(self);
    *out = self;
    return 0;
}
static void *__stdcall task_alloc(TaskAllocator *self, size_t n) {
    (void)self;
    return malloc(n ? n : 1);
}
static void *__stdcall task_realloc(TaskAllocator *self, void *p, size_t n) {
    if (!p)
        return task_alloc(self, n);
    if (!n) {
        free(p);
        return NULL;
    }
    return realloc(p, n);
}
static void __stdcall task_free(TaskAllocator *self, void *p) {
    (void)self;
    if (p)
        free(p);
}
static size_t __stdcall task_size(TaskAllocator *self, void *p) {
    (void)self;
    size_t n = p ? WxeHeapSize(p) : 0;
    return n ? n : SIZE_MAX;
}
static int __stdcall task_owns(TaskAllocator *self, void *p) {
    (void)self;
    return !p ? -1 : WxeHeapSize(p) != 0;
}
static void __stdcall task_minimize(TaskAllocator *self) {
    // The WXE heap returns free blocks directly to its allocator.
    (void)self;
}

u32 WIN(CoGetMalloc, 8) CoGetMalloc(u32 context, TaskAllocator **out) {
    static const void *const vt[] = {
        task_query, task_add, task_release, task_alloc, task_realloc,
        task_free, task_size, task_owns, task_minimize
    };
    static TaskAllocator allocator = {vt, 1};
    if (!out)
        return 0x80070057;
    *out = NULL;
    if (context != 1) // MEMCTX_TASK
        return 0x80070057;
    task_add(&allocator);
    *out = &allocator;
    return 0;
}
#ifndef _M_IX86
__declspec(dllexport) void *CoTaskMemRealloc(void *ptr, size_t n) {
    return task_realloc(NULL, ptr, n);
}
#endif

u32 WIN(SHGetMalloc, 4) SHGetMalloc(TaskAllocator **out) {
    // Shell PIDLs use the same task heap as CoTaskMemFree.
    return CoGetMalloc(1, out);
}
