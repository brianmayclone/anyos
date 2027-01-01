// SPDX-License-Identifier: MIT
// Waitable timers are local dispatcher objects. No helper thread is
// necessary: sample the relevant anyOS clock when observing the signal.
// The state of a timer with a name lies in a section that processes share.
#include "dispatcher.h"
#ifndef _M_X64
#include "runtime.h"
#endif
#include "word_wait.h"
extern uint64_t __stdcall GetTickCount64(void);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(int64_t *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileMappingW(uintptr_t, const void *, u32, u32, u32, const u16 *);
DISPATCH_IMPORT uintptr_t __stdcall OpenFileMappingW(u32, int, const u16 *);
DISPATCH_IMPORT void *__stdcall MapViewOfFile(uintptr_t, u32, u32, u32, size_t);
DISPATCH_IMPORT int __stdcall UnmapViewOfFile(const void *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT uintptr_t __stdcall OpenProcess(u32, int, u32);
DISPATCH_IMPORT int __stdcall GetExitCodeProcess(uintptr_t, u32 *);
DISPATCH_IMPORT u32 __stdcall GetCurrentProcessId(void);
enum { COUNT = 64, MOST_NAME = 260, SHARED_LOOK = 50 }; // ms until a new time from another process is seen
typedef struct {
    int manual, signaled, armed, absolute;
    uint64_t deadline, interval;
    u32 lock; // the process that holds it
} State;
typedef struct {
    DispatchHandle handle;
    State own, *shared;
    uintptr_t section;
    int modify, wait; // TIMER_MODIFY_STATE and SYNCHRONIZE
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
static int ended(u32 pid) {
    uintptr_t process = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
    if (!process) return GetLastError() == 87;
    u32 code = 259;
    int known = GetExitCodeProcess(process, &code);
    CloseHandle(process);
    return known && code != 259;
}
// The state for the holder of the lock. The work with a shared one takes no
// more than some instructions. Its lock passes on if the other process ended
// with it. NULL if a living process still keeps it after MS.
enum { PATIENCE = 200 };
static State *open_state(Timer *t, u32 ms) {
    if (!t->shared) return &t->own;
    const u32 self = GetCurrentProcessId(), start = GetTickCount();
    for (;;) {
        u32 holder = 0;
        if (__atomic_compare_exchange_n(&t->shared->lock, &holder, self, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return t->shared;
        if (GetTickCount() - start >= ms)
            return ended(holder) && __atomic_compare_exchange_n(&t->shared->lock, &holder, self, 0, __ATOMIC_ACQUIRE,
                                                                __ATOMIC_RELAXED) ? t->shared : NULL;
        Sleep(0);
    }
}
static void close_state(Timer *t) {
    if (t->shared) __atomic_store_n(&t->shared->lock, 0, __ATOMIC_RELEASE);
}

typedef struct {
    u32 length;
    void *descriptor;
    int inherit;
} SecurityAttributes;

static void release_state(uintptr_t section, State *shared) {
    if (shared) UnmapViewOfFile(shared);
    if (section) CloseHandle(section);
}
static DispatchHandle publish(int manual, uintptr_t section, State *shared, int modify, int wait) {
    enter();
    for (unsigned i = 0; i < COUNT; i++) {
        DispatchHandle handle = DISPATCH_TIMER | (generation++ & DISPATCH_ID_MASK);
        Timer *t = &timers[handle % COUNT];
        if (t->handle)
            continue;
        *t = (Timer){.handle = handle, .own.manual = manual, .shared = shared, .section = section, .modify = modify, .wait = wait};
        leave();
        return handle;
    }
    leave();
    release_state(section, shared);
    return fail(4);
}
// Names live in a namespace of their own, behind an optional "Local\\".
static int section_name(const u16 *name, u16 out[MOST_NAME + 16]) {
    static const u16 own[] = u"WXE timer ";
    u32 n = 0, leaf = 0, at = 0;
    for (; name[n]; ++n) {
        if (n >= MOST_NAME) return fail(206);
        if (name[n] == '\\') leaf = n + 1;
    }
    for (u32 i = 0; i < leaf; ++i) out[at++] = name[i];
    for (u32 i = 0; own[i]; ++i) out[at++] = own[i];
    for (u32 i = leaf; i <= n; ++i) out[at++] = name[i];
    return 1;
}
static DispatchHandle create(const SecurityAttributes *attrs, int manual, const u16 *name) {
    if (attrs && attrs->inherit) return fail(50);
    // Without a name nobody else can reach the timer.
    if (!name || !*name) return publish(manual, 0, NULL, 1, 1);
    u16 path[MOST_NAME + 16];
    if (!section_name(name, path)) return 0;
    uintptr_t section = CreateFileMappingW(UINTPTR_MAX, attrs, 4, 0, sizeof(State), path);
    if (!section) return 0;
    int exists = GetLastError() == 183;
    State *shared = MapViewOfFile(section, 2, 0, 0, sizeof(State));
    if (!shared) {
        u32 error = GetLastError();
        CloseHandle(section);
        return fail(error);
    }
    if (!exists) shared->manual = manual;
    DispatchHandle h = publish(manual, section, shared, 1, 1);
    if (h) SetLastError(exists ? 183 : 0);
    return h;
}
static const u16 *widen(const char *name, u16 out[MOST_NAME]) {
    return MultiByteToWideChar(0, 0, name, -1, out, MOST_NAME) ? out : NULL;
}
DispatchHandle WIN(CreateWaitableTimerW, 12)
    CreateWaitableTimerW(const SecurityAttributes *attrs, int manual, const u16 *name) {
    return create(attrs, manual, name);
}
DispatchHandle WIN(CreateWaitableTimerA, 12)
    CreateWaitableTimerA(const SecurityAttributes *attrs, int manual, const char *name) {
    u16 wide[MOST_NAME];
    if (name && !widen(name, wide)) return fail(206);
    return create(attrs, manual, name ? wide : NULL);
}
DispatchHandle WIN(OpenWaitableTimerW, 12) OpenWaitableTimerW(u32 access, int inherit, const u16 *name) {
    // TIMER_MODIFY_STATE, or MAXIMUM_ALLOWED, GENERIC_ALL and GENERIC_WRITE
    const int modify = (access & 0x52000002) != 0;
    // SYNCHRONIZE, or MAXIMUM_ALLOWED, GENERIC_ALL and GENERIC_EXECUTE
    const int wait = (access & 0x32100000) != 0;
    u16 path[MOST_NAME + 16];
    if (!name) return fail(87);
    if (inherit) return fail(50);
    if (!section_name(name, path)) return 0;
    uintptr_t section = OpenFileMappingW(2, 0, path);
    if (!section) return 0;
    State *shared = MapViewOfFile(section, 2, 0, 0, sizeof(State));
    if (!shared) {
        u32 error = GetLastError();
        CloseHandle(section);
        return fail(error);
    }
    return publish(0, section, shared, modify, wait);
}
DispatchHandle WIN(OpenWaitableTimerA, 12) OpenWaitableTimerA(u32 access, int inherit, const char *name) {
    u16 wide[MOST_NAME];
    if (name && !widen(name, wide)) return fail(206);
    return OpenWaitableTimerW(access, inherit, name ? wide : NULL);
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
    State *s = t->modify ? open_state(t, PATIENCE) : NULL;
    if (!s) {
        const int allowed = t->modify;
        leave();
        return fail(allowed ? 170 : 5); // ERROR_BUSY
    }
    s->signaled = 0;
    s->absolute = when >= 0;
    s->deadline = s->absolute ? (uint64_t)when : GetTickCount64() * 10000 - (uint64_t)when;
    s->interval = (uint64_t)period * 10000;
    s->armed = 1;
    close_state(t);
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

static uint64_t clock_of(const State *t) {
    if (!t->absolute)
        return GetTickCount64() * 10000;
    int64_t wall = 0;
    GetSystemTimeAsFileTime(&wall);
    return wall;
}
// Milliseconds until the timer is due, rounded up. Somebody can set the wall
// clock, so a wait for a time of day looks again after a second.
static u32 remaining(const State *t) {
    if (!t->armed)
        return UINT32_MAX;
    u32 most = t->absolute ? 1000 : 60000;
    uint64_t now = clock_of(t), left = t->deadline > now ? t->deadline - now : 0;
    // The limit keeps the division within 32 bits.
    return left >= (uint64_t)most * 10000 ? most : ((u32)left + 9999) / 10000;
}
static void refresh(State *t) {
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
    State *s = t->modify ? open_state(t, PATIENCE) : NULL;
    if (!s) {
        const int allowed = t->modify;
        leave();
        return fail(allowed ? 170 : 5); // ERROR_BUSY
    }
    refresh(s); // Cancellation preserves a signal already delivered.
    s->armed = 0;
    close_state(t);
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
    uintptr_t section = t->section;
    State *shared = t->shared;
    t->handle = 0;
    leave();
    changed();
    release_state(section, shared);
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
        if (!t->wait) {
            leave();
            SetLastError(5);
            return UINT32_MAX;
        }
        const u32 past = GetTickCount() - start;
        const u32 rest = ms == UINT32_MAX ? PATIENCE : past < ms ? ms - past : 0;
        State *s = open_state(t, rest < PATIENCE ? rest : PATIENCE);
        int signaled = 0;
        u32 seen = __atomic_load_n(&changes, __ATOMIC_SEQ_CST), left = SHARED_LOOK;
        if (s) {
            refresh(s);
            signaled = s->signaled;
            if (!s->manual)
                s->signaled = 0;
            left = remaining(s);
            if (t->shared && left > SHARED_LOOK)
                left = SHARED_LOOK;
            close_state(t);
        }
        leave();
        if (signaled)
            return 0;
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
