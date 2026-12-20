// SPDX-License-Identifier: MIT
// Windows one-time initialization in the PE process. The low two bits hold
// the state. Completion publishes the aligned context in the same word.
#include <stdint.h>
#ifdef _M_IX86
#include "win32/runtime.h"
#define EXPORT __stdcall
#else
#define EXPORT __declspec(dllexport)
__declspec(dllimport) void SetLastError(unsigned);
__declspec(dllimport) void Sleep(unsigned);
#endif
enum { CHECK_ONLY = 1, ASYNC = 2, FAILED = 4 };
enum { IDLE, BUSY, READY, PARALLEL };

static int fail(unsigned error) {
    SetLastError(error);
    return 0;
}

EXPORT int InitOnceBeginInitialize(uintptr_t *once, unsigned flags,
                                   int *pending, uintptr_t *context) {
    if (!once || (uintptr_t)once % sizeof *once || !pending ||
        (flags && flags != CHECK_ONLY && flags != ASYNC))
        return fail(87);
    for (;;) {
        uintptr_t state = __atomic_load_n(once, __ATOMIC_ACQUIRE);
        if ((state & 3) == READY) {
            *pending = 0;
            if (context) *context = state & ~(uintptr_t)3;
            return 1;
        }
        *pending = 1;
        if (flags == CHECK_ONLY) return fail(31);
        if (state == IDLE) {
            if (__atomic_compare_exchange_n(once, &state, flags == ASYNC ? PARALLEL : BUSY,
                                            0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
                return 1;
            continue;
        }
        if (state == PARALLEL && flags == ASYNC) return 1;
        if (state != BUSY || flags == ASYNC) return fail(87);
        // The synchronous owner will publish a result or reset the word
        // for retry. Yield the CPU while another thread owns initialization.
        Sleep(1);
    }
}

EXPORT int InitOnceComplete(uintptr_t *once, unsigned flags, uintptr_t context) {
    if (!once || (uintptr_t)once % sizeof *once || (context & 3) ||
        (flags && flags != ASYNC && flags != FAILED) || (flags == FAILED && context))
        return fail(87);
    uintptr_t expected = flags == ASYNC ? PARALLEL : BUSY;
    uintptr_t value = flags == FAILED ? IDLE : (context | READY);
    if (!__atomic_compare_exchange_n(once, &expected, value, 0,
                                     __ATOMIC_RELEASE, __ATOMIC_RELAXED))
        return fail(31);
    return 1;
}

typedef int (__stdcall *Initializer)(uintptr_t *, void *, uintptr_t *);
EXPORT int InitOnceExecuteOnce(uintptr_t *once, Initializer init, void *parameter, uintptr_t *out) {
    if (!init)
        return fail(87);
    int pending;
    uintptr_t context = 0;
    if (!InitOnceBeginInitialize(once, 0, &pending, &context))
        return 0;
    if (pending) {
        if (!init(once, parameter, &context)) {
            InitOnceComplete(once, FAILED, 0);
            return 0;
        }
        if (!InitOnceComplete(once, 0, context)) {
            // An unaligned context cannot be published. Release synchronous
            // waiters so that the next owner can retry initialization.
            InitOnceComplete(once, FAILED, 0);
            return 0;
        }
    }
    if (out)
        *out = context;
    return 1;
}

#ifndef _M_IX86
__declspec(dllimport) unsigned GetLastError(void);

// The NT interface shares the Win32 state word, returns STATUS_PENDING
// to the initializer and preserves the caller's Win32 last-error value.
EXPORT unsigned RtlRunOnceBeginInitialize(uintptr_t *once, unsigned flags, uintptr_t *out) {
    unsigned saved = GetLastError();
    int pending = 0;
    int ok = InitOnceBeginInitialize(once, flags, &pending, out);
    unsigned status = ok ? (pending ? 0x103u : 0u)
                         : GetLastError() == 31 ? 0xc0000001u : 0xc000000du;
    SetLastError(saved);
    return status;
}

EXPORT unsigned RtlRunOnceExecuteOnce(uintptr_t *once, Initializer init, void *parameter, uintptr_t *out) {
    unsigned saved = GetLastError();
    int ok = InitOnceExecuteOnce(once, init, parameter, out);
    SetLastError(saved);
    return ok ? 0u : !once || !init ? 0xc000000du : 0xc0000001u;
}

EXPORT unsigned RtlRunOnceComplete(uintptr_t *once, unsigned flags, uintptr_t context) {
    unsigned saved = GetLastError();
    int ok = InitOnceComplete(once, flags, context);
    unsigned status = ok ? 0u : GetLastError() == 31 ? 0xc0000001u : 0xc000000du;
    SetLastError(saved);
    return status;
}
#endif
