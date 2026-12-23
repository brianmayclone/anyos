// SPDX-License-Identifier: MIT
// PE32 multimedia timers, and the queries of devices WXE does not provide:
// waveform capture, MCI, ACM conversion, power schemes and counters. They
// report "no such device" so that programs use their fallback.
#include "runtime.h"
extern u32 __stdcall CreateEventW(const u32 *, int, int, const u16 *);
extern u32 __stdcall CreateThread(const u32 *, u32, u32 (__stdcall *)(void *), void *, u32, u32 *);
extern u32 __stdcall GetCurrentThreadId(void);
extern u32 __stdcall GetProcessHeap(void);
extern u32 __stdcall WaitForSingleObject(u32, u32);
extern void *__stdcall HeapAlloc(u32, u32, u32);
extern int __stdcall CloseHandle(u32);
extern int __stdcall HeapFree(u32, u32, void *);
extern int __stdcall SetEvent(u32);
extern int __stdcall PulseEvent(u32);

enum { TIMERS = 16, PERIODIC = 1, EVENT_SET = 0x10, EVENT_PULSE = 0x20, KILL_SYNCHRONOUS = 0x100 };
typedef void (__stdcall *TimerRoutine)(u32, u32, u32, u32, u32);
typedef struct Worker Worker;
typedef struct {
    u32 id, delay, flags, user, target, users, stopped, done;
    Worker *worker;
} Timer;
// A worker outlives its timer for a while. Sound libraries set a new one-shot
// timer from each callback, which would otherwise create a thread every time.
struct Worker {
    u32 signal, tid;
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
        else ((TimerRoutine)PTR(t->target))(t->id, 0, t->user, 0, 0);
        if (!(t->flags & PERIODIC)) break;
        due += t->delay;
        // Skip ticks that are already over instead of catching up in a burst.
        if ((int)(GetTickCount() - due) > (int)t->delay) due = GetTickCount();
    }
}
static u32 __stdcall run(void *arg) {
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
    u32 thread = w->signal ? CreateThread(NULL, 0, run, w, 0, NULL) : 0;
    if (thread) {
        CloseHandle(thread);
        return 1;
    }
    if (w->signal) CloseHandle(w->signal);
    HeapFree(GetProcessHeap(), 0, w);
    return 0;
}
u32 WIN(timeSetEvent, 20) timeSetEvent(u32 delay, u32 resolution, u32 target, u32 user, u32 flags) {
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

enum { BAD_DEVICE = 2, BAD_HANDLE = 5, NO_DRIVER = 6 };
u32 WIN(waveInGetNumDevs, 0) waveInGetNumDevs(void) { return 0; }
#define NO_CAPS(name) u32 WIN(name, 12) name(u32 id, void *caps, u32 n) { return (void)id, (void)caps, (void)n, BAD_DEVICE; }
NO_CAPS(waveInGetDevCapsA)
NO_CAPS(waveInGetDevCapsW)
NO_CAPS(waveOutGetDevCapsA)
NO_CAPS(waveOutGetDevCapsW)
u32 WIN(waveInOpen, 24) waveInOpen(u32 *out, u32 id, const void *f, u32 callback, u32 instance, u32 flags) {
    (void)id; (void)f; (void)callback; (void)instance; (void)flags;
    if (out) *out = 0;
    return BAD_DEVICE;
}
#define NO_WAVE(name) u32 WIN(name, 4) name(u32 h) { return (void)h, BAD_HANDLE; }
NO_WAVE(waveInClose)
NO_WAVE(waveInStart)
NO_WAVE(waveInStop)
NO_WAVE(waveInReset)
#define NO_BUFFER(name) u32 WIN(name, 12) name(u32 h, void *b, u32 n) { return (void)h, (void)b, (void)n, BAD_HANDLE; }
NO_BUFFER(waveInPrepareHeader)
NO_BUFFER(waveInUnprepareHeader)
NO_BUFFER(waveInAddBuffer)
NO_BUFFER(waveOutGetPosition)
#define NO_MCI(name) u32 WIN(name, 16) name(u32 id, u32 msg, u32 flags, void *p) { return (void)id, (void)msg, (void)flags, (void)p, 266; }
NO_MCI(mciSendCommandA) // MCIERR_CANNOT_LOAD_DRIVER
NO_MCI(mciSendCommandW)

// Audio Compression Manager without an installed codec.
u32 WIN(acmFormatSuggest, 20) acmFormatSuggest(u32 driver, void *in, void *out, u32 n, u32 flags) {
    return (void)driver, (void)in, (void)out, (void)n, (void)flags, NO_DRIVER;
}
u32 WIN(acmStreamOpen, 32) acmStreamOpen(u32 *out, u32 driver, void *from, void *to, void *filter, u32 callback, u32 user, u32 flags) {
    (void)driver; (void)from; (void)to; (void)filter; (void)callback; (void)user; (void)flags;
    if (out) *out = 0;
    return 512; // ACMERR_NOTPOSSIBLE
}
u32 WIN(acmStreamSize, 16) acmStreamSize(u32 h, u32 in, u32 *out, u32 flags) {
    return (void)h, (void)in, (void)out, (void)flags, BAD_HANDLE;
}
NO_BUFFER(acmStreamPrepareHeader)
NO_BUFFER(acmStreamUnprepareHeader)
NO_BUFFER(acmStreamConvert)

static int unsupported(void) {
    SetLastError(50);
    return 0;
}
u32 WIN(CallNtPowerInformation, 20) CallNtPowerInformation(u32 level, void *in, u32 in_size, void *out, u32 out_size) {
    return (void)level, (void)in, (void)in_size, (void)out, (void)out_size, 0xc0000002u; // STATUS_NOT_IMPLEMENTED
}
#include "power_caps.h"
int WIN(GetActivePwrScheme, 4) GetActivePwrScheme(u32 *id) { return (void)id, unsupported(); }
int WIN(SetActivePwrScheme, 12) SetActivePwrScheme(u32 id, void *global, void *policy) {
    return (void)id, (void)global, (void)policy, unsupported();
}
int WIN(ReadProcessorPwrScheme, 8) ReadProcessorPwrScheme(u32 id, void *policy) { return (void)id, (void)policy, unsupported(); }
int WIN(WriteProcessorPwrScheme, 8) WriteProcessorPwrScheme(u32 id, void *policy) { return (void)id, (void)policy, unsupported(); }

enum { NO_COUNTERS = 0xc0000bb8u, BAD_QUERY = 0xc0000bbcu }; // PDH_CSTATUS_NO_OBJECT, PDH_INVALID_HANDLE
u32 WIN(PdhOpenQueryA, 12) PdhOpenQueryA(const char *source, u32 user, u32 *out) {
    (void)source; (void)user;
    if (out) *out = 0;
    return NO_COUNTERS;
}
u32 WIN(PdhAddCounterA, 16) PdhAddCounterA(u32 query, const char *path, u32 user, u32 *out) {
    (void)query; (void)path; (void)user;
    if (out) *out = 0;
    return BAD_QUERY;
}
u32 WIN(PdhCollectQueryData, 4) PdhCollectQueryData(u32 query) { return (void)query, BAD_QUERY; }
u32 WIN(PdhCloseQuery, 4) PdhCloseQuery(u32 query) { return (void)query, BAD_QUERY; }
u32 WIN(PdhGetFormattedCounterValue, 16) PdhGetFormattedCounterValue(u32 counter, u32 format, u32 *type, void *value) {
    return (void)counter, (void)format, (void)type, (void)value, BAD_QUERY;
}
u32 WIN(InternetSetStatusCallback, 8) InternetSetStatusCallback(u32 h, void *routine) {
    (void)h; (void)routine;
    unsupported();
    return UINT32_MAX; // INTERNET_INVALID_STATUS_CALLBACK
}
u32 WIN(GetInterfaceInfo, 8) GetInterfaceInfo(void *out, u32 *bytes) { return (void)out, (void)bytes, 232; } // ERROR_NO_DATA
u32 WIN(GetIfEntry, 4) GetIfEntry(void *row) { return row ? 50 : 87; }
