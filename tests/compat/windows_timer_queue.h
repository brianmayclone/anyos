// SPDX-License-Identifier: MIT
// Same callback and lifecycle probes for i386 and AMD64.
typedef void (__stdcall *QueueCallback)(void *, unsigned char);
__declspec(dllimport) int __stdcall CreateTimerQueueTimer(uintptr_t *, uintptr_t, QueueCallback,
                                                         void *, unsigned, unsigned, unsigned);
__declspec(dllimport) int __stdcall DeleteTimerQueueTimer(uintptr_t, uintptr_t, uintptr_t);

typedef struct {
    uintptr_t fired, resume;
    unsigned count;
} QueueProbe;
static void __stdcall queue_callback(void *arg, unsigned char fired) {
    QueueProbe *p = arg;
    if (!fired)
        return;
    __atomic_add_fetch(&p->count, 1, __ATOMIC_RELAXED);
    SetEvent(p->fired);
    if (p->resume)
        WaitForSingleObject(p->resume, 5000);
}

static int test_timer_queue(void) {
    uintptr_t timer = 0, finished = CreateEventExW(0, 0, 0, 0x1f0003);
    QueueProbe probe;
    probe.fired = CreateEventExW(0, 0, 0, 0x1f0003);
    probe.count = 0;
    probe.resume = 0;
    if (!finished || !probe.fired ||
        CreateTimerQueueTimer(&timer, 0, queue_callback, &probe, 10, 10, 8) || GetLastError() != 87 ||
        !CreateTimerQueueTimer(&timer, 0, queue_callback, &probe, 30000, 0, 0) ||
        !DeleteTimerQueueTimer(0, timer, UINTPTR_MAX) ||
        DeleteTimerQueueTimer(0, timer, 0) || GetLastError() != 6 || WaitForSingleObject(probe.fired, 0) != 258)
        return 0;
    if (!CreateTimerQueueTimer(&timer, 0, queue_callback, &probe, 2, 20, 0x20) ||
        WaitForSingleObject(probe.fired, 3000) || WaitForSingleObject(probe.fired, 3000) ||
        !DeleteTimerQueueTimer(0, timer, UINTPTR_MAX) || probe.count < 2)
        return 0;
    ResetEvent(probe.fired);
    probe.count = 0;
    probe.resume = CreateEventExW(0, 0, 0, 0x1f0003);
    if (!probe.resume || !CreateTimerQueueTimer(&timer, 0, queue_callback, &probe, 0, 0, 0) ||
        WaitForSingleObject(probe.fired, 3000) || DeleteTimerQueueTimer(0, timer, finished) ||
        GetLastError() != 997 || WaitForSingleObject(finished, 0) != 258 ||
        !SetEvent(probe.resume) || WaitForSingleObject(finished, 3000) || probe.count != 1)
        return 0;
    return CloseHandle(probe.fired) && CloseHandle(probe.resume) && CloseHandle(finished);
}
