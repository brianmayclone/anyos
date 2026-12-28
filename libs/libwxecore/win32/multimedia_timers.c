// SPDX-License-Identifier: MIT
// timeSetEvent and timeKillEvent of winmm.dll, and PulseEvent, for PE32 and PE32+.
#include "dispatcher.h"
#define CALL __stdcall
#ifdef _M_IX86
#define SECURITY const u32 *
#else
#define SECURITY const void *
#endif
DISPATCH_IMPORT DispatchHandle CALL CreateEventW(SECURITY, int, int, const u16 *);
DISPATCH_IMPORT DispatchHandle CALL CreateThread(SECURITY, size_t, u32 (CALL *)(void *), void *, u32, u32 *);
DISPATCH_IMPORT u32 CALL GetCurrentThreadId(void);
DISPATCH_IMPORT DispatchHandle CALL GetProcessHeap(void);
DISPATCH_IMPORT void *CALL HeapAlloc(DispatchHandle, u32, size_t);
DISPATCH_IMPORT int CALL HeapFree(DispatchHandle, u32, void *);
u32 CALL WaitForSingleObject(DispatchHandle, u32);
int CALL CloseHandle(DispatchHandle);
DISPATCH_IMPORT int CALL SetEvent(DispatchHandle);
DISPATCH_IMPORT int CALL ResetEvent(DispatchHandle);

int WIN(PulseEvent, 4) PulseEvent(DispatchHandle event) {
    if (!SetEvent(event)) return 0;
    Sleep(0);
    return ResetEvent(event);
}

enum { TIMERS = 64, PERIODIC = 1, EVENT_SET = 0x10, EVENT_PULSE = 0x20, KILL_SYNCHRONOUS = 0x100 };
typedef void (CALL *TimerRoutine)(u32, u32, uintptr_t, uintptr_t, uintptr_t);
typedef struct Worker Worker;
typedef struct {
    u32 id, delay, flags, users, stopped, done;
    uintptr_t user, target;
    Worker *worker;
} Timer;
// A worker outlives its timer for a while. Sound libraries set a new one-shot
// timer from each callback, which would otherwise create a thread every time.
struct Worker {
    DispatchHandle signal;
    u32 tid;
    Timer *job;
    Worker *next;
};
enum { IDLE_MS = 5000 };
static Timer *timers[TIMERS];
static Worker *idle;
static u32 lock, serial;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
// The caller holds the lock. The slot keeps one reference, the worker another.
static void drop(Timer *t) {
    if (!--t->users) HeapFree(GetProcessHeap(), 0, t);
}
// Wait for work. Returns NULL once the worker left the idle list for good.
static Timer *next_job(Worker *w) {
    for (;;) {
        enter();
        Timer *t = w->job;
        leave();
        if (t) return t;
        if (WaitForSingleObject(w->signal, IDLE_MS) != 258) continue;
        enter();
        if (!w->job) {
            for (Worker **at = &idle; *at; at = &(*at)->next)
                if (*at == w) {
                    *at = w->next;
                    break;
                }
            leave();
            return NULL;
        }
        leave();
    }
}
static void serve(Worker *w, Timer *t) {
    u32 due = GetTickCount() + t->delay;
    for (;;) {
        int left = (int)(due - GetTickCount());
        u32 result = WaitForSingleObject(w->signal, left > 0 ? (u32)left : 0);
        if (__atomic_load_n(&t->stopped, __ATOMIC_ACQUIRE)) break;
        if (result != 258) continue; // the signal that announced this timer
        if (t->flags & EVENT_SET) SetEvent(t->target);
        else if (t->flags & EVENT_PULSE) PulseEvent(t->target);
        else ((TimerRoutine)t->target)(t->id, 0, t->user, 0, 0);
        if (!(t->flags & PERIODIC)) break;
        due += t->delay;
        // Skip ticks that are already over instead of catching up in a burst.
        if ((int)(GetTickCount() - due) > (int)t->delay) due = GetTickCount();
    }
}
static u32 CALL run(void *arg) {
    Worker *w = arg;
    w->tid = GetCurrentThreadId();
    for (Timer *t; (t = next_job(w));) {
        serve(w, t);
        enter();
        for (u32 i = 0; i < TIMERS; ++i)
            if (timers[i] == t) {
                timers[i] = NULL;
                drop(t);
            }
        w->job = NULL;
        w->next = idle;
        idle = w;
        __atomic_store_n(&t->done, 1, __ATOMIC_RELEASE);
        drop(t);
        leave();
    }
    CloseHandle(w->signal);
    HeapFree(GetProcessHeap(), 0, w);
    return 0;
}
// The caller holds the lock.
static int assign(Timer *t) {
    Worker *w = idle;
    if (w) {
        idle = w->next;
        t->worker = w;
        w->job = t;
        SetEvent(w->signal);
        return 1;
    }
    if (!(w = HeapAlloc(GetProcessHeap(), 8, sizeof *w))) return 0;
    t->worker = w;
    w->job = t;
    w->signal = CreateEventW(NULL, 0, 0, NULL);
    DispatchHandle thread = w->signal ? CreateThread(NULL, 0, run, w, 0, NULL) : 0;
    if (thread) {
        CloseHandle(thread);
        return 1;
    }
    if (w->signal) CloseHandle(w->signal);
    HeapFree(GetProcessHeap(), 0, w);
    return 0;
}
u32 WIN(timeSetEvent, 20) timeSetEvent(u32 delay, u32 resolution, uintptr_t target, uintptr_t user, u32 flags) {
    (void)resolution;
    if (!delay || delay > 1000000 || !target || (flags & ~(PERIODIC | EVENT_SET | EVENT_PULSE | KILL_SYNCHRONOUS)))
        return 0;
    Timer *t = HeapAlloc(GetProcessHeap(), 8, sizeof *t);
    if (!t) return 0;
    *t = (Timer){.delay = delay, .flags = flags, .user = user, .target = target, .users = 2};
    enter();
    u32 id = 0;
    for (u32 i = 0; i < TIMERS; ++i)
        if (!timers[i]) {
            serial = (serial + 1) & 0xffff;
            t->id = id = (serial + 1) * TIMERS + i;
            // The worker needs the lock before it can retire the slot.
            if (assign(t)) timers[i] = t;
            else id = 0;
            break;
        }
    leave();
    if (!id) HeapFree(GetProcessHeap(), 0, t);
    return id;
}
u32 WIN(timeKillEvent, 4) timeKillEvent(u32 id) {
    enter();
    Timer *t = timers[id % TIMERS];
    if (!t || t->id != id) {
        leave();
        return 97; // TIMERR_NOCANDO
    }
    // A timer in its slot still owns its worker.
    timers[id % TIMERS] = NULL;
    __atomic_store_n(&t->stopped, 1, __ATOMIC_RELEASE);
    SetEvent(t->worker->signal);
    int wait = (t->flags & KILL_SYNCHRONOUS) && t->worker->tid != GetCurrentThreadId();
    if (!wait) drop(t);
    leave();
    if (wait) {
        while (!__atomic_load_n(&t->done, __ATOMIC_ACQUIRE)) Sleep(1);
        enter();
        drop(t);
        leave();
    }
    return 0;
}
