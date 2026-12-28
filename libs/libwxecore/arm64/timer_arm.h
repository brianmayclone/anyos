// SPDX-License-Identifier: MIT
// Included after win32/timer.c so every wait uses its state and lock.
#include "timer_api.h"
_Static_assert(IS_WXE_TIMER(DISPATCH_TIMER), "timer handle tag");
__attribute__((dllimport)) u32 WxeWaitAny(u32, void *const *, u32);
__attribute__((dllimport)) u32 WxeWaitAll(u32, void *const *, u32);
extern void *CreateEventW(void *, int, int, const u16 *);
extern int CloseHandle(void *);
extern u32 GetLastError(void);

static DispatchHandle create_ex(const SecurityAttributes *attrs, const void *name, u32 flags, u32 access) {
    // All timers use the performance counter for relative deadlines.
    if (flags & ~3u) return fail(87);
    if (access & 0x20000000u) access |= 0x100000; // generic execute
    if (access & 0x40000000u) access |= 2; // generic write
    if (access & (0x10000000u | 0x02000000u)) access |= 0x1f0003; // all/maximum
    return create(attrs, flags & 1, name, access);
}
DispatchHandle WIN(CreateWaitableTimerExW, 16)
CreateWaitableTimerExW(const SecurityAttributes *attrs, const u16 *name, u32 flags, u32 access) {
    return create_ex(attrs, name, flags, access);
}
DispatchHandle WIN(CreateWaitableTimerExA, 16)
CreateWaitableTimerExA(const SecurityAttributes *attrs, const char *name, u32 flags, u32 access) {
    return create_ex(attrs, name, flags, access);
}

// A timer can prevent the native wait from ever being called. Check the
// native handles first, without consuming any signal or taking a mutex.
// Wait-any always selects the first, signaled event. Wait-all cannot take
// the set containing the unsignaled event. At least one slot is free.
static int validate_native(u32 n, void **native, int all) {
    void *event = CreateEventW(NULL, 1, !all, NULL);
    if (!event) return 0;
    native[0] = event;
    u32 status = all ? WxeWaitAll(n + 1, native, 0) : WxeWaitAny(n + 1, native, 0);
    u32 error = GetLastError();
    CloseHandle(event);
    SetLastError(error);
    return status != UINT32_MAX;
}

u32 wait_with_timers(u32 count, void *const *handles, int all, u32 ms) {
    if (count == 1) return wait_timer((uintptr_t)handles[0], ms);
    void *native[64];
    u32 index[64], n = 0, start = GetTickCount();
    for (u32 i = 0; i < count; ++i) {
        if (!IS_WXE_TIMER(handles[i])) {
            index[n] = i;
            native[++n] = handles[i];
        } else if (all) {
            for (u32 j = 0; j < i; ++j)
                if (handles[j] == handles[i]) { SetLastError(87); return UINT32_MAX; }
        }
    }
    if (n && !validate_native(n, native, all)) return UINT32_MAX;
    for (;;) {
        u32 first = count, pending = 0, left = UINT32_MAX;
        enter();
        for (u32 i = 0; i < count; ++i) {
            uintptr_t h = (uintptr_t)handles[i];
            if (!IS_WXE_TIMER(h)) continue;
            Timer *t = &timers[h % COUNT];
            if (t->handle != h || !(t->rights & 0x100000)) {
                u32 error = t->handle == h ? 5 : 6;
                leave();
                SetLastError(error);
                return UINT32_MAX;
            }
            refresh(t);
            if (t->signaled) {
                if (first == count) first = i;
            } else {
                ++pending;
                u32 next = remaining(t);
                if (next < left) left = next;
            }
        }
        // Take native objects atomically with timer consumption. Only a
        // zero-timeout native wait runs while holding the timer lock.
        if (all && !pending) {
            u32 status = n ? WxeWaitAll(n, native + 1, 0) : 0;
            if (status != 258) {
                if (status != UINT32_MAX)
                    for (u32 i = 0; i < count; ++i) {
                        if (!IS_WXE_TIMER(handles[i])) continue;
                        Timer *t = &timers[(uintptr_t)handles[i] % COUNT];
                        if (!t->manual) t->signaled = 0;
                    }
                leave();
                return status;
            }
        } else if (!all) {
            // Win32 chooses the lowest signaled index, including when a
            // native object and timer have both become signaled.
            u32 before = 0;
            while (before < n && index[before] < first) ++before;
            u32 status = before ? WxeWaitAny(before, native + 1, 0) : 258;
            if (status != 258) {
                leave();
                if (status == UINT32_MAX) return status;
                return (status & 0x80) + index[status & 63];
            }
            if (first != count) {
                Timer *t = &timers[(uintptr_t)handles[first] % COUNT];
                if (!t->manual) t->signaled = 0;
                leave();
                return first;
            }
        }
        u32 seen = __atomic_load_n(&changes, __ATOMIC_SEQ_CST);
        leave();
        // Pure timer waits sleep until a deadline or rearm. There is no
        // joint kernel/user wait queue, so revisit native readiness each
        // millisecond when a native signal could complete the wait.
        if (n && (!all || !pending) && left > 1) left = 1;
        if (ms != UINT32_MAX) {
            u32 elapsed = GetTickCount() - start;
            if (elapsed >= ms) return 258;
            if (left > ms - elapsed) left = ms - elapsed;
        }
        if (left) word_wait(&changes, seen, left);
    }
}
