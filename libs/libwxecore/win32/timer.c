// SPDX-License-Identifier: MIT
// Waitable timers are local dispatcher objects. No helper thread is
// necessary: sample the relevant anyOS clock when observing the signal.
#include "dispatcher.h"
#ifndef _M_X64
#include "runtime.h"
#endif
#include "word_wait.h"
extern uint64_t __stdcall GetTickCount64(void);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(int64_t *);
enum { COUNT = 64 };
typedef struct {
    DispatchHandle handle;
    int manual, signaled, armed, absolute;
    uint64_t deadline, interval;
} Timer;
static Timer timers[COUNT];
static u32 generation, lock;
// Counts what a waiting thread has to hear of at once: a new time or the end
// of a timer.
static u32 changes;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static void changed(void) {
    __atomic_fetch_add(&changes, 1, __ATOMIC_SEQ_CST);
    word_wake(&changes, UINT32_MAX);
}
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}

typedef struct {
    u32 length;
    void *descriptor;
    int inherit;
} SecurityAttributes;

static DispatchHandle create(const SecurityAttributes *attrs, int manual, const void *name) {
    if (name || (attrs && (attrs->descriptor || attrs->inherit)))
        return fail(50);
    enter();
    for (unsigned i = 0; i < COUNT; i++) {
        DispatchHandle handle = DISPATCH_TIMER | (generation++ & DISPATCH_ID_MASK);
        Timer *t = &timers[handle % COUNT];
        if (t->handle)
            continue;
        *t = (Timer){.handle = handle, .manual = manual};
        leave();
        return handle;
    }
    leave();
    return fail(4);
}
DispatchHandle WIN(CreateWaitableTimerW, 12)
    CreateWaitableTimerW(const SecurityAttributes *attrs, int manual, const u16 *name) {
    return create(attrs, manual, name);
}
DispatchHandle WIN(CreateWaitableTimerA, 12)
    CreateWaitableTimerA(const SecurityAttributes *attrs, int manual, const char *name) {
    return create(attrs, manual, name);
}
// Timers have no names yet, so none of any program can be opened by one.
static DispatchHandle open_named(const void *name) { return fail(name ? 2 : 87); }
DispatchHandle WIN(OpenWaitableTimerW, 12) OpenWaitableTimerW(u32 access, int inherit, const u16 *name) {
    (void)access, (void)inherit;
    return open_named(name);
}
DispatchHandle WIN(OpenWaitableTimerA, 12) OpenWaitableTimerA(u32 access, int inherit, const char *name) {
    (void)access, (void)inherit;
    return open_named(name);
}

int WIN(SetWaitableTimerEx, 28)
    SetWaitableTimerEx(DispatchHandle h, const int64_t *due, int period, void *callback,
                       void *arg, void *wake, u32 delay) {
    (void)arg;
    (void)delay; // A coalescing tolerance allows firing at the exact deadline.
    if (!due || period < 0)
        return fail(87);
    if (callback || wake)
        return fail(50);
    int64_t when = *due;
    Timer *t = &timers[h % COUNT];
    enter();
    if (!h || t->handle != h) {
        leave();
        return fail(6);
    }
    t->signaled = 0;
    t->absolute = when >= 0;
    t->deadline = t->absolute ? (uint64_t)when : GetTickCount64() * 10000 - (uint64_t)when;
    t->interval = (uint64_t)period * 10000;
    t->armed = 1;
    leave();
    changed();
    return 1;
}
int WIN(SetWaitableTimer, 24)
    SetWaitableTimer(DispatchHandle h, const int64_t *due, int period, void *callback, void *arg, int resume) {
    if (resume)
        return fail(50);
    return SetWaitableTimerEx(h, due, period, callback, arg, NULL, 0);
}

static uint64_t clock_of(const Timer *t) {
    if (!t->absolute)
        return GetTickCount64() * 10000;
    int64_t wall = 0;
    GetSystemTimeAsFileTime(&wall);
    return wall;
}
// Milliseconds until the timer is due, rounded up. Somebody can set the wall
// clock, so a wait for a time of day looks again after a second.
static u32 remaining(const Timer *t) {
    if (!t->armed)
        return UINT32_MAX;
    u32 most = t->absolute ? 1000 : 60000;
    uint64_t now = clock_of(t), left = t->deadline > now ? t->deadline - now : 0;
    // The limit keeps the division within 32 bits.
    return left >= (uint64_t)most * 10000 ? most : ((u32)left + 9999) / 10000;
}
static void refresh(Timer *t) {
    if (!t->armed)
        return;
    uint64_t now = clock_of(t);
    if (now < t->deadline)
        return;
    t->signaled = 1;
    if (!t->interval) {
        t->armed = 0;
        return;
    }
    // Skip missed periods without accumulating drift, even for an
    // absolute first deadline far in the past. No i386 CRT 64-bit divide.
    uint64_t delta = now - t->deadline, step = t->interval;
    while (step <= delta / 2)
        step *= 2;
    while (step >= t->interval) {
        if (step <= delta)
            delta -= step;
        step /= 2;
    }
    t->deadline = now + (t->interval - delta);
}
int WIN(CancelWaitableTimer, 4) CancelWaitableTimer(DispatchHandle h) {
    Timer *t = &timers[h % COUNT];
    enter();
    if (!h || t->handle != h) {
        leave();
        return fail(6);
    }
    refresh(t); // Cancellation preserves a signal already delivered.
    t->armed = 0;
    leave();
    return 1;
}
int close_timer(DispatchHandle h) {
    Timer *t = &timers[h % COUNT];
    enter();
    if (!h || t->handle != h) {
        leave();
        return fail(6);
    }
    t->handle = 0;
    leave();
    changed();
    return 1;
}
u32 wait_timer(DispatchHandle h, u32 ms) {
    Timer *t = &timers[h % COUNT];
    u32 start = GetTickCount();
    for (;;) {
        enter();
        if (!h || t->handle != h) {
            leave();
            SetLastError(6);
            return UINT32_MAX;
        }
        refresh(t);
        if (t->signaled) {
            if (!t->manual)
                t->signaled = 0;
            leave();
            return 0;
        }
        u32 seen = __atomic_load_n(&changes, __ATOMIC_SEQ_CST), left = remaining(t);
        leave();
        if (ms != UINT32_MAX) {
            u32 spent = GetTickCount() - start;
            if (spent >= ms)
                return 258;
            if (ms - spent < left)
                left = ms - spent;
        }
        word_wait(&changes, seen, left);
    }
}
