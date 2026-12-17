// SPDX-License-Identifier: MIT
// Waitable timers are local dispatcher objects. No helper thread is
// necessary: sample the relevant anyOS clock when observing the signal.
#include "dispatcher.h"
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
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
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
    if (name || (attrs && (attrs->length != sizeof(*attrs) || attrs->descriptor || attrs->inherit)))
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
    return 1;
}
int WIN(SetWaitableTimer, 24)
    SetWaitableTimer(DispatchHandle h, const int64_t *due, int period, void *callback, void *arg, int resume) {
    if (resume)
        return fail(50);
    return SetWaitableTimerEx(h, due, period, callback, arg, NULL, 0);
}

static void refresh(Timer *t) {
    if (!t->armed)
        return;
    uint64_t now;
    if (t->absolute) {
        int64_t wall = 0;
        GetSystemTimeAsFileTime(&wall);
        now = wall;
    } else
        now = GetTickCount64() * 10000;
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
        leave();
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
