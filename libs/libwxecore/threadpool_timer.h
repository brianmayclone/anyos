// SPDX-License-Identifier: MIT
// Timer and wait objects of the thread pool. One scheduler thread sleeps until
// the nearest deadline or the first signalled object and submits the work.
u32 __stdcall WaitForMultipleObjectsEx(u32, const Handle *, int, u32, int);
extern uint64_t __stdcall GetTickCount64(void);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(int64_t *);

enum { SLICE = 63 };
static Handle scheduler;

// The 32-bit runtime has no 64-bit division.
static uint64_t quotient(uint64_t n, u32 by) {
#ifdef _M_IX86
    u32 high = (u32)(n >> 32) / by, rest = (u32)(n >> 32) % by, low;
    __asm__("divl %4" : "=a"(low), "=d"(rest) : "a"((u32)n), "d"(rest), "r"(by));
    return (uint64_t)high << 32 | low;
#else
    return n / by;
#endif
}

// FILETIME: negative is relative, positive an absolute time, in 100 ns.
static uint64_t deadline(int64_t time) {
    if (time > 0) {
        int64_t now;
        GetSystemTimeAsFileTime(&now);
        time = now >= time ? 0 : now - time;
    }
    return GetTickCount64() + quotient((uint64_t)-time + 9999, 10000);
}

static void fire(Work *w, u32 result) {
    if (w->kind == TIMER && w->period) {
        // Keep the phase and let a slow callback skip elapsed periods.
        uint64_t late = GetTickCount64() - w->due;
        w->due += (uint64_t)w->period * (quotient(late, w->period) + 1);
        if (w->pending)
            return;
    } else
        w->armed = 0;
    w->result = result;
    submit(w);
}

static u32 __stdcall schedule(void *arg) {
    (void)arg;
    Handle handles[SLICE + 1] = {scheduler};
    Work *owners[SLICE + 1];
    u32 cursor = 0;
    enter();
    for (;;) {
        uint64_t now = GetTickCount64(), next = UINT64_MAX;
        u32 count = 1, waits = 0, last = cursor;
        for (u32 n = 0; n < NWORK; ++n) {
            u32 i = (cursor + n) % NWORK;
            Work *w = &works[i];
            if (!w->armed)
                continue;
            if (w->due <= now) {
                fire(w, 258);
                if (!w->armed)
                    continue;
            }
            if (w->due < next)
                next = w->due;
            if (w->kind != WAIT)
                continue;
            ++waits;
            if (count <= SLICE) {
                handles[count] = w->target;
                owners[count++] = w;
                last = i + 1;
            }
        }
        cursor = last % NWORK;
        u32 delay = next == UINT64_MAX ? UINT32_MAX : next - now > 0x7fffffff ? 0x7fffffff : (u32)(next - now);
        // More objects than one wait can hold take turns.
        if (waits >= count && delay > 10)
            delay = 10;
        leave();
        u32 status = WaitForMultipleObjectsEx(count, handles, 0, delay, 0);
        enter();
        u32 index = status < count ? status : status - 0x80 < count ? status - 0x80 : 0;
        if (status == UINT32_MAX) {
            // One target is no longer a valid handle. Stop only its wait.
            for (u32 i = 1; i < count; ++i)
                if (owners[i]->armed && owners[i]->target == handles[i] &&
                    dispatch_wait(handles[i], 0) == UINT32_MAX)
                    owners[i]->armed = 0;
        } else if (index) {
            Work *w = owners[index];
            if (w->armed && w->kind == WAIT && w->target == handles[index])
                fire(w, 0);
        }
    }
}

static int arm(Work *w, int kind, const int64_t *time, u32 period, Handle target, int armed) {
    enter();
    if (!available(w) || w->kind != kind) {
        leave();
        SetLastError(87);
        return 0;
    }
    if (armed && !scheduler) {
        scheduler = CreateEventW(NULL, 0, 0, NULL);
        Handle thread = scheduler ? CreateThread(NULL, 0, schedule, NULL, 0, NULL) : 0;
        if (thread)
            dispatch_close(thread);
        else if (scheduler) {
            dispatch_close(scheduler);
            scheduler = 0;
        }
        armed = thread != 0;
    }
    int before = w->armed;
    w->due = armed && time ? deadline(*time) : UINT64_MAX;
    w->period = period;
    w->target = target;
    w->armed = armed;
    if (scheduler)
        SetEvent(scheduler);
    leave();
    return before;
}

static Work *create(int kind, WorkProc fn, void *context, const Environment *env) {
    Work *w = CreateThreadpoolWork(fn, context, env);
    if (w)
        w->kind = kind;
    return w;
}
WIN(CreateThreadpoolTimer, 12) Work *CreateThreadpoolTimer(WorkProc fn, void *context, const Environment *env) {
    return create(TIMER, fn, context, env);
}
WIN(CreateThreadpoolWait, 12) Work *CreateThreadpoolWait(WaitProc fn, void *context, const Environment *env) {
    return create(WAIT, (WorkProc)(void *)fn, context, env);
}
// A window only permits a later call, which coalesces timers.
WIN(SetThreadpoolTimerEx, 16) int SetThreadpoolTimerEx(Work *w, const int64_t *time, u32 period, u32 window) {
    (void)window;
    return arm(w, TIMER, time, period, 0, time != NULL);
}
WIN(SetThreadpoolTimer, 16) void SetThreadpoolTimer(Work *w, const int64_t *time, u32 period, u32 window) {
    SetThreadpoolTimerEx(w, time, period, window);
}
WIN(IsThreadpoolTimerSet, 4) int IsThreadpoolTimerSet(Work *w) {
    enter();
    int set = available(w) && w->kind == TIMER && w->armed;
    leave();
    return set;
}
WIN(SetThreadpoolWaitEx, 16) int SetThreadpoolWaitEx(Work *w, Handle target, const int64_t *time, void *reserved) {
    (void)reserved;
    return arm(w, WAIT, time, 0, target, target != 0);
}
WIN(SetThreadpoolWait, 12) void SetThreadpoolWait(Work *w, Handle target, const int64_t *time) {
    SetThreadpoolWaitEx(w, target, time, NULL);
}
WIN(WaitForThreadpoolTimerCallbacks, 8) void WaitForThreadpoolTimerCallbacks(Work *w, int cancel) {
    WaitForThreadpoolWorkCallbacks(w, cancel);
}
WIN(WaitForThreadpoolWaitCallbacks, 8) void WaitForThreadpoolWaitCallbacks(Work *w, int cancel) {
    WaitForThreadpoolWorkCallbacks(w, cancel);
}
WIN(CloseThreadpoolTimer, 4) void CloseThreadpoolTimer(Work *w) { CloseThreadpoolWork(w); }
WIN(CloseThreadpoolWait, 4) void CloseThreadpoolWait(Work *w) { CloseThreadpoolWork(w); }

WIN(TrySubmitThreadpoolCallback, 12) int TrySubmitThreadpoolCallback(SimpleProc fn, void *context, const Environment *env) {
    Work *w = create(SIMPLE, (WorkProc)(void *)fn, context, env);
    if (!w)
        return 0;
    enter();
    int ok = submit(w);
    w->closed = 1; // Released after the callback. A cleanup group can still wait.
    if (!ok)
        settle(w);
    leave();
    return ok;
}
WIN(SetEventWhenCallbackReturns, 8) void SetEventWhenCallbackReturns(Instance *instance, Handle event) {
    instance->event = event;
}
WIN(FreeLibraryWhenCallbackReturns, 8) void FreeLibraryWhenCallbackReturns(Instance *instance, uintptr_t module) {
    instance->module = module;
}
WIN(LeaveCriticalSectionWhenCallbackReturns, 8) void LeaveCriticalSectionWhenCallbackReturns(Instance *instance, void *section) {
    instance->section = section;
}
