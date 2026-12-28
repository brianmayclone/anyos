// SPDX-License-Identifier: MIT
// Native ARM64 thread pool. Use auto-reset events to bound all waits and
// exercise both routes into a wait callback, signalling and timing out.
typedef unsigned U32;
typedef long long Time;
typedef void *Handle;
typedef void (*Action)(void *, void *, Handle);
typedef void (*WaitAction)(void *, void *, Handle, U32);

#define IMPORT __declspec(dllimport)
IMPORT Handle CreateEventW(const void *, int, int, const unsigned short *);
IMPORT U32 WaitForSingleObject(Handle, U32);
IMPORT int SetEvent(Handle);
IMPORT int CloseHandle(Handle);
IMPORT U32 GetCurrentThreadId(void);
IMPORT Handle CreateThreadpoolWork(Action, void *, const void *);
IMPORT void SubmitThreadpoolWork(Handle);
IMPORT void WaitForThreadpoolWorkCallbacks(Handle, int);
IMPORT void CloseThreadpoolWork(Handle);
IMPORT Handle CreateThreadpoolTimer(Action, void *, const void *);
IMPORT void SetThreadpoolTimer(Handle, const Time *, U32, U32);
IMPORT int IsThreadpoolTimerSet(Handle);
IMPORT void WaitForThreadpoolTimerCallbacks(Handle, int);
IMPORT void CloseThreadpoolTimer(Handle);
IMPORT Handle CreateThreadpoolWait(WaitAction, void *, const void *);
IMPORT void SetThreadpoolWait(Handle, Handle, const Time *);
IMPORT void WaitForThreadpoolWaitCallbacks(Handle, int);
IMPORT void CloseThreadpoolWait(Handle);
IMPORT void SetEventWhenCallbackReturns(void *, Handle);
IMPORT __declspec(noreturn) void ExitProcess(U32);
IMPORT Handle CreateWaitableTimerExW(void *, const unsigned short *, U32, U32);
IMPORT int SetWaitableTimer(Handle, const Time *, int, void *, void *, int);
IMPORT int CancelWaitableTimer(Handle);
IMPORT U32 WaitForMultipleObjects(U32, const Handle *, int, U32);
IMPORT U32 GetLastError(void);

static void timers(void) {
    Time due = -50000; // 5 ms
    Handle timer = CreateWaitableTimerExW(0, 0, 2, 0x100002);
    Handle event = CreateEventW(0, 0, 0, 0);
    Handle pair[] = {event, timer};
    if (!timer || !event || !SetWaitableTimer(timer, &due, 0, 0, 0, 0)) ExitProcess(90);
    if (WaitForMultipleObjects(2, pair, 0, 3000) != 1 || WaitForSingleObject(timer, 0) != 258)
        ExitProcess(91);
    if (!SetEvent(event) || !SetWaitableTimer(timer, &due, 0, 0, 0, 0) ||
        WaitForMultipleObjects(2, pair, 1, 3000) || WaitForSingleObject(event, 0) != 258)
        ExitProcess(92);
    if (!CancelWaitableTimer(timer) || !CloseHandle(timer) || !CloseHandle(event)) ExitProcess(93);
    Handle restricted = CreateWaitableTimerExW(0, 0, 0, 0x100000);
    if (!restricted || SetWaitableTimer(restricted, &due, 0, 0, 0, 0) ||
        GetLastError() != 5 || !CloseHandle(restricted)) ExitProcess(94);
}


static Handle done, target, work, timer, wait;
static U32 primary;
static volatile U32 called, outcome;

static void complete(void *instance, void *context, Handle object) {
    if (!instance || context != &work || object != work || GetCurrentThreadId() == primary)
        ExitProcess(61);
    ++called;
    SetEventWhenCallbackReturns(instance, done);
}

static void tick(void *instance, void *context, Handle object) {
    if (!instance || context != &timer || object != timer || GetCurrentThreadId() == primary)
        ExitProcess(62);
    if (!SetEvent(target)) ExitProcess(63);
}

static void notify(void *instance, void *context, Handle object, U32 status) {
    if (!instance || context != &wait || object != wait || GetCurrentThreadId() == primary)
        ExitProcess(64);
    outcome = status;
    SetEventWhenCallbackReturns(instance, done);
}

void mainCRTStartup(void) {
    timers();
    primary = GetCurrentThreadId();
    done = CreateEventW(0, 0, 0, 0);
    target = CreateEventW(0, 0, 0, 0);
    if (!done || !target) ExitProcess(65);
    work = CreateThreadpoolWork(complete, &work, 0);
    if (!work) ExitProcess(66);
    SubmitThreadpoolWork(work);
    if (WaitForSingleObject(done, 5000)) ExitProcess(67);
    WaitForThreadpoolWorkCallbacks(work, 0);
    if (called != 1) ExitProcess(68);
    CloseThreadpoolWork(work);

    wait = CreateThreadpoolWait(notify, &wait, 0);
    timer = CreateThreadpoolTimer(tick, &timer, 0);
    if (!wait || !timer) ExitProcess(69);
    const Time relative = -200000; // 20 milliseconds
    outcome = ~0u;
    SetThreadpoolWait(wait, target, 0);
    SetThreadpoolTimer(timer, &relative, 0, 0);
    if (WaitForSingleObject(done, 5000)) ExitProcess(70);
    WaitForThreadpoolTimerCallbacks(timer, 0);
    WaitForThreadpoolWaitCallbacks(wait, 0);
    if (outcome != 0 || IsThreadpoolTimerSet(timer)) ExitProcess(71);
    CloseThreadpoolTimer(timer);

    SetThreadpoolWait(wait, target, &relative);
    if (WaitForSingleObject(done, 5000)) ExitProcess(72);
    WaitForThreadpoolWaitCallbacks(wait, 0);
    if (outcome != 258) ExitProcess(73);
    SetThreadpoolWait(wait, 0, 0);
    CloseThreadpoolWait(wait);
    if (!CloseHandle(target) || !CloseHandle(done)) ExitProcess(74);
    ExitProcess(42);
}
