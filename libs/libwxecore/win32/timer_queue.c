// SPDX-License-Identifier: MIT
// Default process timer queue. A single scheduler sleeps on an auto-reset
// event until the nearest deadline. Client code always runs outside the lock.
#include "dispatcher.h"
typedef DispatchHandle Handle;
typedef void (__stdcall *CallbackProc)(void *, unsigned char);
typedef u32 (__stdcall *Worker)(void *);
DISPATCH_IMPORT Handle __stdcall CreateThread(const u32 *, uintptr_t, Worker, void *, u32, u32 *);
DISPATCH_IMPORT Handle __stdcall CreateEventW(const u32 *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(Handle);
DISPATCH_IMPORT u32 __stdcall GetCurrentThreadId(void);
extern uint64_t __stdcall GetTickCount64(void);

enum { CAPACITY = 64, TIMER_THREAD = 0x20, LONG_WORK = 0x10, ONLY_ONCE = 8 };
typedef struct {
    Handle id, completion;
    CallbackProc proc;
    void *context;
    uint64_t deadline;
    u32 period, flags, active;
    int armed, deleting;
} Entry;

typedef struct {
    Entry *owner;
    u32 tid;
} Work;

static Entry entries[CAPACITY];
static Work tasks[CAPACITY];
static Handle changed;
static u32 generation, lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
static int fail(u32 e) { SetLastError(e); return 0; }

static u32 __stdcall invoke(void *arg) {
    Work *work = arg;
    enter();
    Entry *t = work->owner;
    work->tid = GetCurrentThreadId();
    leave();
    t->proc(t->context, 1);

    enter();
    *work = (Work){0};
    Handle signal = 0;
    if (!--t->active && t->deleting) {
        signal = t->completion;
        *t = (Entry){0};
    }
    leave();
    if (signal)
        SetEvent(signal);
    return 0;
}

static void advance(Entry *t, uint64_t now) {
    if (!t->period) {
        t->armed = 0;
        return;
    }
    // Preserve the phase across scheduler delays. Skip elapsed intervals.
    uint64_t late = now - t->deadline, step = t->period;
    while (step <= late / 2)
        step *= 2;
    while (step >= t->period) {
        if (step <= late)
            late -= step;
        step >>= 1;
    }
    t->deadline = now + t->period - late;
}

static u32 __stdcall schedule(void *arg) {
    Handle event = (Handle)arg;
    for (;;) {
        enter();
        Entry *t = NULL;
        for (u32 i = 0; i < CAPACITY; ++i)
            if (entries[i].armed && (!t || entries[i].deadline < t->deadline))
                t = &entries[i];
        if (!t) {
            changed = 0;
            leave();
            dispatch_close(event);
            return 0;
        }
        uint64_t now = GetTickCount64();
        if (t->deadline > now) {
            uint64_t delta = t->deadline - now;
            leave();
            dispatch_wait(event, delta >= UINT32_MAX ? UINT32_MAX - 1 : (u32)delta);
            continue;
        }
        Work *work = NULL;
        for (u32 i = 0; i < CAPACITY; ++i)
            if (!tasks[i].owner) {
                work = &tasks[i];
                break;
            }
        if (!work) {
            leave();
            dispatch_wait(event, 10);
            continue;
        }
        work->owner = t;
        ++t->active;
        if (t->flags & TIMER_THREAD) {
            advance(t, now);
            leave();
            invoke(work);
            continue;
        }
        Handle worker = CreateThread(NULL, 0, invoke, work, 0, NULL);
        if (!worker) {
            --t->active;
            work->owner = NULL;
            leave();
            dispatch_wait(event, 10);
            continue;
        }
        advance(t, now);
        leave();
        dispatch_close(worker);
    }
}

int WIN(CreateTimerQueueTimer, 28)
    CreateTimerQueueTimer(Handle *out, Handle queue, CallbackProc proc, void *ctx, u32 due,
                          u32 period, u32 flags) {
    if (!out || !proc || ((flags & ONLY_ONCE) && period))
        return fail(87);
    if (queue)
        return fail(6);
    if (flags & ~(TIMER_THREAD | LONG_WORK | ONLY_ONCE))
        return fail(50);
    enter();
    for (u32 i = 0; i < CAPACITY; ++i) {
        Handle h = DISPATCH_QUEUE_TIMER | (generation++ & DISPATCH_ID_MASK);
        Entry *t = &entries[h % CAPACITY];
        if (t->id)
            continue;
        if (!changed) {
            changed = CreateEventW(NULL, 0, 0, NULL);
            Handle worker = changed ? CreateThread(NULL, 0, schedule, (void *)changed, 0, NULL) : 0;
            if (!worker) {
                if (changed)
                    dispatch_close(changed);
                changed = 0;
                leave();
                return fail(8);
            }
            dispatch_close(worker);
        } else {
            SetEvent(changed);
        }
        *t = (Entry){.id = h, .proc = proc, .context = ctx, .deadline = GetTickCount64() + due,
                     .period = period, .flags = flags, .armed = 1};
        *out = h;
        leave();
        return 1;
    }
    leave();
    return fail(4);
}

int WIN(DeleteTimerQueueTimer, 12) DeleteTimerQueueTimer(Handle queue, Handle h, Handle completion) {
    if (queue || !h)
        return fail(6);
    int wait = completion == UINTPTR_MAX;
    enter();
    Entry *t = &entries[h % CAPACITY];
    if (t->id != h || t->deleting) {
        leave();
        return fail(6);
    }
    if (wait && t->active) {
        u32 tid = GetCurrentThreadId();
        for (u32 i = 0; i < CAPACITY; ++i) {
            if (tasks[i].owner == t && tasks[i].tid == tid) {
                leave();
                return fail(1131); // ERROR_POSSIBLE_DEADLOCK
            }
        }
        completion = CreateEventW(NULL, 0, 0, NULL);
        if (!completion) {
            leave();
            return fail(8);
        }
    }
    if (changed)
        SetEvent(changed);
    if (!t->active) {
        *t = (Entry){0};
        leave();
        return wait || !completion || SetEvent(completion);
    }
    t->armed = 0;
    t->deleting = 1;
    t->completion = completion;
    leave();
    if (!wait)
        return fail(997); // ERROR_IO_PENDING. The last callback signals completion.
    u32 status = dispatch_wait(completion, UINT32_MAX);
    dispatch_close(completion);
    return status == 0;
}
