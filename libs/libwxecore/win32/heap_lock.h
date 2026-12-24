// SPDX-License-Identifier: MIT
// HeapLock keeps every other thread out of the heaps of the process until
// HeapUnlock. One lock serves all of them, as they share their storage.
#pragma once
#ifndef _M_IX86
DISPATCH_IMPORT u32 GetCurrentThreadId(void);
DISPATCH_IMPORT void Sleep(u32);
#endif
static u32 heap_owner, heap_depth;
static int heap_barred(void) {
    u32 owner = __atomic_load_n(&heap_owner, __ATOMIC_SEQ_CST);
    return __builtin_expect(owner != 0, 0) && owner != GetCurrentThreadId();
}
static void heap_gate(void) {
    while (heap_barred()) Sleep(1);
}
static void heap_settle(void); // Wait for calls that were already inside.
int WIN(HeapLock, 4) HeapLock(uintptr_t heap) {
    if (!heap) {
        SetLastError(6);
        return 0;
    }
    u32 me = GetCurrentThreadId(), nobody = 0;
    if (__atomic_load_n(&heap_owner, __ATOMIC_RELAXED) != me) {
        while (!__atomic_compare_exchange_n(&heap_owner, &nobody, me, 0, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED)) {
            nobody = 0;
            Sleep(1);
        }
        heap_settle();
    }
    ++heap_depth;
    return 1;
}
int WIN(HeapUnlock, 4) HeapUnlock(uintptr_t heap) {
    if (!heap || __atomic_load_n(&heap_owner, __ATOMIC_RELAXED) != GetCurrentThreadId()) {
        SetLastError(heap ? 158 : 6); // ERROR_NOT_LOCKED
        return 0;
    }
    if (!--heap_depth) __atomic_store_n(&heap_owner, 0, __ATOMIC_SEQ_CST);
    return 1;
}
