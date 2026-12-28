// SPDX-License-Identifier: MIT
#include "child.h"
#include "timer_api.h"
// Windows ARM64 kernel32 synchronization. All WXE services enter through
// ntdll. The kernel owns named objects, waiting queues and TLS/FLS slots.
#include <stdint.h>
#include <stddef.h>

#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
typedef uint32_t u32;
typedef uint64_t u64;
typedef void *Handle;
typedef void (*Destructor)(void *);
typedef struct { Destructor call; void *value; } Callback;

extern u32 GetCurrentThreadId(void);
EXPORT u32 GetLastError(void);
EXPORT void SetLastError(u32);
extern u32 WaitForSingleObject(Handle, u32);
extern int CloseHandle(Handle);

IMPORT u32 NtDelayExecution(u32, const int64_t *);
IMPORT u32 WxeWaitAny(u32, const Handle *, u32);
IMPORT u32 WxeWaitAll(u32, const Handle *, u32);
IMPORT u32 WxeWaitWord(const volatile u32 *, u32, u32);
IMPORT u32 WxeWakeWord(const volatile u32 *, u32);
IMPORT int WxeQueueCondition(void *);
IMPORT int WxeWaitCondition(void *, u32);
IMPORT void WxeWakeCondition(void *);
IMPORT void WxeWakeAll(void *);
IMPORT u32 WxeFlsFree(u32, Callback *);
IMPORT u32 WxeFlsExit(u32, Callback *);

// These service signatures and return values match their Win32 entry
// points, including the last two arguments of CreateSemaphoreEx in X4/X5.
#define SERVICE(type, name, params, args) \
    IMPORT type Wxe##name params; \
    EXPORT type name params { return Wxe##name args; }

SERVICE(int, SwitchToThread, (void), ())
SERVICE(int, SetEvent, (Handle h), (h))
SERVICE(int, ResetEvent, (Handle h), (h))
SERVICE(int, ReleaseMutex, (Handle h), (h))
SERVICE(int, ReleaseSemaphore, (Handle h, int n, int *old), (h, n, old))
#define OBJECT_SERVICES(suffix, ch) \
    SERVICE(Handle, CreateEvent##suffix, (void *sa, int manual, int set, const ch *name), (sa, manual, set, name)) \
    SERVICE(Handle, CreateEventEx##suffix, (void *sa, const ch *name, u32 flags, u32 rights), (sa, name, flags, rights)) \
    SERVICE(Handle, OpenEvent##suffix, (u32 rights, int inherit, const ch *name), (rights, inherit, name)) \
    SERVICE(Handle, CreateMutex##suffix, (void *sa, int owned, const ch *name), (sa, owned, name)) \
    SERVICE(Handle, CreateMutexEx##suffix, (void *sa, const ch *name, u32 flags, u32 rights), (sa, name, flags, rights)) \
    SERVICE(Handle, OpenMutex##suffix, (u32 rights, int inherit, const ch *name), (rights, inherit, name)) \
    SERVICE(Handle, CreateSemaphore##suffix, (void *sa, int n, int max, const ch *name), (sa, n, max, name)) \
    SERVICE(Handle, CreateSemaphoreEx##suffix, (void *sa, int n, int max, const ch *name, u32 flags, u32 rights), \
            (sa, n, max, name, flags, rights)) \
    SERVICE(Handle, OpenSemaphore##suffix, (u32 rights, int inherit, const ch *name), (rights, inherit, name))

OBJECT_SERVICES(A, char)
OBJECT_SERVICES(W, uint16_t)
#undef OBJECT_SERVICES

SERVICE(u32, TlsAlloc, (void), ())
SERVICE(int, TlsFree, (u32 index), (index))
SERVICE(void *, TlsGetValue, (u32 index), (index))
SERVICE(int, TlsSetValue, (u32 index, void *value), (index, value))
#undef SERVICE

EXPORT void *TlsGetValue2(u32 index) {
    u32 saved = GetLastError();
    void *value = TlsGetValue(index);
    SetLastError(saved);
    return value;
}

// The kernel removes one value before returning each callback. Destructors
// may enter the FLS API again without running under a kernel lock.
int free_default_slot(u32 index) {
    Callback cb;
    for (;;) {
        u32 status = WxeFlsFree(index, &cb);
        if (status != 2) return status == 1;
        cb.call(cb.value);
    }
}

EXPORT void WxeFlsCleanup(void) {
    extern void release_current_fiber(void);
    release_current_fiber();
    Callback cb;
    u32 index = 0;
    while ((index = WxeFlsExit(index, &cb)) != 0) cb.call(cb.value);
    extern void wxe_drop_apcs(void);
    wxe_drop_apcs();
}

// Disk completions are queued before the initiating call returns.
extern int wxe_run_apcs(void);
EXPORT u32 SleepEx(u32 ms, int alertable) {
    if (alertable && wxe_run_apcs()) return 0xc0; // WAIT_IO_COMPLETION
    int64_t interval = -(int64_t)ms * 10000;
    while (!NtDelayExecution(alertable != 0, &interval) && ms == UINT32_MAX) {}
    return 0;
}
EXPORT void Sleep(u32 ms) { SleepEx(ms, 0); }

EXPORT u32 WaitForSingleObjectEx(Handle h, u32 ms, int alertable) {
    if (alertable && wxe_run_apcs()) return 0xc0;
    return WaitForSingleObject(h, ms);
}

EXPORT u32 WaitForMultipleObjects(u32 count, const Handle *handles, int all, u32 ms) {
    if (!count || count > 64 || !handles) {
        SetLastError(87);
        return UINT32_MAX;
    }
    // A first thread and its process have different wait identities.
    // Wait-all rejects two aliases of the same kernel process. Use a thread
    // slot while it exists, and a signalled event for an already exited child.
    extern Handle OpenThread(u32, int, u32);
    extern u32 GetThreadId(Handle);
    Handle native[64];
    int timers = 0;
    u32 ready = 0, result = UINT32_MAX;
    for (; ready < count; ++ready) {
        Handle h = handles[ready];
        native[ready] = h;
        timers |= IS_WXE_TIMER(h);
        if (!FIRST(h)) continue;
        Handle owner = (Handle)OWNER(h);
        if (!all) {
            native[ready] = owner;
            continue;
        }
        u32 tid = GetThreadId(h);
        if (!tid) break;
        Handle thread = OpenThread(0x100000, 0, tid);
        if (!thread && WaitForSingleObject(owner, 0) == 0)
            thread = CreateEventW(NULL, 1, 1, NULL);
        if (!thread) break;
        native[ready] = thread;
    }
    if (ready == count)
        result = timers ? wait_with_timers(count, native, all, ms)
                        : all ? WxeWaitAll(count, native, ms) : WxeWaitAny(count, native, ms);
    u32 error = GetLastError();
    if (all) for (u32 i = 0; i < ready; ++i)
        if (FIRST(handles[i])) CloseHandle(native[i]);
    SetLastError(error);
    return result;
}

EXPORT u32 WaitForMultipleObjectsEx(u32 count, const Handle *handles, int all, u32 ms, int alertable) {
    if (alertable && count && count <= 64 && handles && wxe_run_apcs()) return 0xc0;
    return WaitForMultipleObjects(count, handles, all, ms);
}

// LockSemaphore holds the same three states as the Win64 runtime. Only
// the owner edits the recursion and lock counters. Publish ownership before
// allowing recursive acquisition and clear it before waking a waiter.
typedef struct {
    void *debug;
    int32_t count;
    u32 recursion;
    u64 owner;
    u32 gate, reserved;
    u64 spin;
} Critical;
_Static_assert(sizeof(Critical) == 40 && offsetof(Critical, gate) == 24, "RTL_CRITICAL_SECTION");

EXPORT int InitializeCriticalSectionEx(Critical *cs, u32 spin, u32 flags) {
    (void)flags; // no debug records
    *cs = (Critical){.count = -1, .spin = spin};
    return 1;
}
EXPORT int InitializeCriticalSectionAndSpinCount(Critical *cs, u32 spin) {
    return InitializeCriticalSectionEx(cs, spin, 0);
}
EXPORT void InitializeCriticalSection(Critical *cs) { InitializeCriticalSectionEx(cs, 0, 0); }
EXPORT void DeleteCriticalSection(Critical *cs) { (void)cs; }
EXPORT u32 SetCriticalSectionSpinCount(Critical *cs, u32 spin) {
    return (u32)__atomic_exchange_n(&cs->spin, spin, __ATOMIC_RELAXED);
}

static int enter(Critical *cs, int wait) {
    u64 self = GetCurrentThreadId();
    if (__atomic_load_n(&cs->owner, __ATOMIC_RELAXED) != self) {
        u32 old = 0;
        if (!__atomic_compare_exchange_n(&cs->gate, &old, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
            if (!wait) return 0;
            u32 spins = (u32)__atomic_load_n(&cs->spin, __ATOMIC_RELAXED);
            if (spins > 4096) spins = 4096;
            while (spins-- && __atomic_load_n(&cs->gate, __ATOMIC_RELAXED))
                __asm__ volatile ("yield");
            // Claim a contended lock as 2, passing the wakeup on to the
            // next sleeper when the final recursive acquisition is released.
            while (__atomic_exchange_n(&cs->gate, 2, __ATOMIC_ACQUIRE))
                WxeWaitWord(&cs->gate, 2, UINT32_MAX);
        }
        __atomic_store_n(&cs->owner, self, __ATOMIC_RELAXED);
    }
    cs->count++;
    cs->recursion++;
    return 1;
}
EXPORT void EnterCriticalSection(Critical *cs) { enter(cs, 1); }
EXPORT int TryEnterCriticalSection(Critical *cs) { return enter(cs, 0); }
EXPORT void LeaveCriticalSection(Critical *cs) {
    cs->count--;
    if (--cs->recursion) return;
    __atomic_store_n(&cs->owner, 0, __ATOMIC_RELAXED);
    if (__atomic_exchange_n(&cs->gate, 0, __ATOMIC_RELEASE) == 2) WxeWakeWord(&cs->gate, 1);
}

// As in win32/sync.c, use the low DWORD for reader count, exclusive
// ownership and the sleeper bit. Initialize the full ARM64 pointer slot.
#define EXCLUSIVE 0x7fffffffu
#define SLEEPERS 0x80000000u
typedef struct { u32 state, reserved; } Slim;
EXPORT void InitializeSRWLock(Slim *lock) { *lock = (Slim){0}; }

static int try_slim(Slim *lock, int shared) {
    u32 old = __atomic_load_n(&lock->state, __ATOMIC_RELAXED);
    while (shared ? (old & EXCLUSIVE) < EXCLUSIVE - 1 : !(old & EXCLUSIVE)) {
        u32 value = shared ? old + 1 : old | EXCLUSIVE;
        if (__atomic_compare_exchange_n(&lock->state, &old, value, 0,
                                         __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) return 1;
    }
    return 0;
}
static void acquire_slim(Slim *lock, int shared) {
    u32 spins = 128;
    while (!try_slim(lock, shared)) {
        if (spins) {
            --spins;
            __asm__ volatile ("yield");
            continue;
        }
        u32 old = __atomic_load_n(&lock->state, __ATOMIC_RELAXED);
        // Recheck the requested mode before parking. A writer may have
        // released the lock between try_slim and this second observation.
        if (shared ? (old & EXCLUSIVE) < EXCLUSIVE - 1 : !(old & EXCLUSIVE)) continue;
        if (!(old & SLEEPERS) && !__atomic_compare_exchange_n(&lock->state, &old, old | SLEEPERS,
                                                               0, __ATOMIC_RELAXED, __ATOMIC_RELAXED))
            continue;
        WxeWaitWord(&lock->state, old | SLEEPERS, UINT32_MAX);
        spins = 128;
    }
}
EXPORT int TryAcquireSRWLockExclusive(Slim *lock) { return try_slim(lock, 0); }
EXPORT int TryAcquireSRWLockShared(Slim *lock) { return try_slim(lock, 1); }
EXPORT void AcquireSRWLockExclusive(Slim *lock) { acquire_slim(lock, 0); }
EXPORT void AcquireSRWLockShared(Slim *lock) { acquire_slim(lock, 1); }

EXPORT void ReleaseSRWLockExclusive(Slim *lock) {
    if (__atomic_exchange_n(&lock->state, 0, __ATOMIC_RELEASE) & SLEEPERS)
        WxeWakeWord(&lock->state, UINT32_MAX);
}
EXPORT void ReleaseSRWLockShared(Slim *lock) {
    u32 old = __atomic_load_n(&lock->state, __ATOMIC_RELAXED);
    u32 next;
    do {
        next = (old & EXCLUSIVE) == 1 ? 0 : old - 1;
    } while (!__atomic_compare_exchange_n(&lock->state, &old, next, 0,
                                            __ATOMIC_RELEASE, __ATOMIC_RELAXED));
    if (!next && (old & SLEEPERS)) WxeWakeWord(&lock->state, UINT32_MAX);
}

EXPORT void InitializeConditionVariable(u64 *cv) { *cv = 0; }
EXPORT void WakeAllConditionVariable(void *cv) { WxeWakeAll(cv); }
EXPORT void WakeConditionVariable(void *cv) { WxeWakeCondition(cv); }

// Register before releasing the lock. A wake between QueueCondition and
// WaitCondition is retained by the kernel for this thread.
static int queue(void *cv, void *lock, u32 flags) {
    if (!cv || !lock || flags > 1) {
        SetLastError(87);
        return 0;
    }
    if (!WxeQueueCondition(cv)) {
        SetLastError(8);
        return 0;
    }
    return 1;
}
EXPORT int SleepConditionVariableCS(void *cv, Critical *cs, u32 ms) {
    if (!queue(cv, cs, 0)) return 0;
    LeaveCriticalSection(cs);
    int status = WxeWaitCondition(cv, ms);
    EnterCriticalSection(cs);
    return status;
}
EXPORT int SleepConditionVariableSRW(void *cv, Slim *lock, u32 ms, u32 flags) {
    if (!queue(cv, lock, flags)) return 0;
    if (flags) ReleaseSRWLockShared(lock);
    else ReleaseSRWLockExclusive(lock);
    int status = WxeWaitCondition(cv, ms);
    acquire_slim(lock, flags);
    return status;
}

// Unsuffixed Interlocked operations provide full ordering on ARM64.
// CompareExchange returns the observed value, not the success flag.
#define ORDER __ATOMIC_SEQ_CST
#define INTERLOCKED(suffix, type) \
    EXPORT type InterlockedIncrement##suffix(volatile type *p) { return __atomic_add_fetch(p, 1, ORDER); } \
    EXPORT type InterlockedDecrement##suffix(volatile type *p) { return __atomic_sub_fetch(p, 1, ORDER); } \
    EXPORT type InterlockedAdd##suffix(volatile type *p, type v) { return __atomic_add_fetch(p, v, ORDER); } \
    EXPORT type InterlockedExchangeAdd##suffix(volatile type *p, type v) { return __atomic_fetch_add(p, v, ORDER); } \
    EXPORT type InterlockedAnd##suffix(volatile type *p, type v) { return __atomic_fetch_and(p, v, ORDER); } \
    EXPORT type InterlockedOr##suffix(volatile type *p, type v) { return __atomic_fetch_or(p, v, ORDER); } \
    EXPORT type InterlockedXor##suffix(volatile type *p, type v) { return __atomic_fetch_xor(p, v, ORDER); } \
    EXPORT type InterlockedExchange##suffix(volatile type *p, type v) { return __atomic_exchange_n(p, v, ORDER); } \
    EXPORT type InterlockedCompareExchange##suffix(volatile type *p, type v, type expected) { \
        __atomic_compare_exchange_n(p, &expected, v, 0, ORDER, ORDER); \
        return expected; \
    }
INTERLOCKED(8, uint8_t)
INTERLOCKED(16, uint16_t)
INTERLOCKED(, u32)
INTERLOCKED(64, u64)
#undef INTERLOCKED

EXPORT void *InterlockedExchangePointer(void *volatile *p, void *value) {
    return __atomic_exchange_n(p, value, ORDER);
}
EXPORT void *InterlockedCompareExchangePointer(void *volatile *p, void *value, void *expected) {
    __atomic_compare_exchange_n(p, &expected, value, 0, ORDER, ORDER);
    return expected;
}

// The destination is a 16-byte aligned Windows pair. Clang lowers this to
// LDAXP/STLXP on baseline ARM64 without an out-of-line atomic runtime.
typedef unsigned __int128 Pair;
EXPORT uint8_t InterlockedCompareExchange128(volatile Pair *address, u64 hi, u64 lo, u64 *observed) {
    Pair expected = ((Pair)observed[1] << 64) | observed[0];
    Pair replacement = ((Pair)hi << 64) | lo;
    int success = __atomic_compare_exchange_n(address, &expected, replacement, 0, ORDER, ORDER);
    observed[0] = expected;
    observed[1] = expected >> 64;
    return success;
}
#undef ORDER

// Reuse the PE address wait queue with kernel32-local handle operations.
typedef Handle DispatchHandle;
#define WIN(name, bytes) EXPORT
#define dispatch_close CloseHandle
#define dispatch_wait WaitForSingleObject
#include "../win32/address_wait.h"
#undef dispatch_wait
#undef dispatch_close
#undef WIN

// These shared sources normally import Sleep and the last-error routines
// from another DLL. Here all three are exported by this same kernel32.
#define dllimport dllexport
#include "../once.c"
#include "../slist.c"
#undef dllimport
