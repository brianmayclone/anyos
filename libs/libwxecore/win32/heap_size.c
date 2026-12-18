// SPDX-License-Identifier: MIT
// The heap service returns zero for invalid blocks. Valid allocations,
// including malloc(0), have at least one usable byte under WXE.
#include "dispatcher.h"
DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT int *_errno(void);
#ifdef _M_IX86
static size_t WxeHeapSize(const void *p) { return wxe_call(0x203, U(p), 0, 0, 0); }
#else
DISPATCH_IMPORT size_t WxeHeapSize(const void *);
#define CRT __declspec(dllexport)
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
    if (heap == GetProcessHeap() && !(flags & ~1u)) {
        size_t size = WxeHeapSize(p);
        if (size)
            return size;
    }
    SetLastError(87);
    return SIZE_MAX;
}
