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
