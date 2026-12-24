// SPDX-License-Identifier: MIT
// Work items, thread pool objects, timer queues and working set limits of
// 32-bit and 64-bit programs. Exit 0, or the line that failed.
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ H;
#define STD __stdcall
#define API(type) __declspec(dllimport) type STD
API(void) ExitProcess(u32);
API(H) CreateEventW(void *, int, int, void *);
API(int) SetEvent(H);
API(u32) WaitForSingleObject(H, u32);
API(u32) GetLastError(void);
API(void) Sleep(u32);
API(int) QueueUserWorkItem(u32(STD *)(void *), void *, u32);
API(void *) CreateThreadpool(void *);
API(void) SetThreadpoolThreadMaximum(void *, u32);
API(void) CloseThreadpool(void *);
API(void *) CreateThreadpoolCleanupGroup(void);
API(void) CloseThreadpoolCleanupGroupMembers(void *, int, void *);
API(void) CloseThreadpoolCleanupGroup(void *);
API(void *) CreateThreadpoolWork(void *, void *, void *);
API(void) SubmitThreadpoolWork(void *);
API(void) WaitForThreadpoolWorkCallbacks(void *, int);
API(void) CloseThreadpoolWork(void *);
API(void *) CreateThreadpoolTimer(void *, void *, void *);
API(void) SetThreadpoolTimer(void *, const long long *, u32, u32);
API(void) WaitForThreadpoolTimerCallbacks(void *, int);
API(void) CloseThreadpoolTimer(void *);
API(void *) CreateThreadpoolWait(void *, void *, void *);
API(void) SetThreadpoolWait(void *, H, const long long *);
API(void) WaitForThreadpoolWaitCallbacks(void *, int);
API(void) CloseThreadpoolWait(void *);
API(void) SetEventWhenCallbackReturns(void *, H);
API(H) CreateTimerQueue(void);
API(int) DeleteTimerQueueEx(H, H);
API(int) CreateTimerQueueTimer(H *, H, void(STD *)(void *, unsigned char), void *, u32, u32, u32);
API(int) DeleteTimerQueueTimer(H, H, H);
API(H) GetCurrentProcess(void);
API(int) SetProcessWorkingSetSize(H, H, H);
API(int) GetProcessWorkingSetSize(H, H *, H *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ADD(p) __atomic_add_fetch(&(p), 1, __ATOMIC_SEQ_CST)

static volatile u32 calls, cleaned, result = 99;
static H event, gate;
static u32 STD item(void *p) {
    if (ADD(calls) == *(u32 *)p) SetEvent(event);
    return 0;
}
static void STD work(void *instance, void *context, void *object) {
    CHECK(instance && context == &calls && object);
    ADD(calls);
}
static void STD timer(void *instance, void *context, void *object) {
    CHECK(instance && context == &event && object);
    if (ADD(calls) == 3) SetEventWhenCallbackReturns(instance, event);
}
static void STD waited(void *instance, void *context, void *object, u32 status) {
    CHECK(instance && context == &gate && object);
    result = status;
    SetEvent(event);
}
static void STD cleanup(void *context, void *cookie) {
    CHECK(context == &calls && cookie == &cleaned);
    ADD(cleaned);
}
static void STD queued(void *context, unsigned char fired) {
    CHECK(context == &calls && fired);
    ADD(calls);
    SetEvent(event);
    if (gate) WaitForSingleObject(gate, 5000);
}

void STD start(void) {
    u32 many = 200;
    event = CreateEventW(0, 0, 0, 0);
    CHECK(!QueueUserWorkItem(0, 0, 0) && GetLastError() == 87);
    for (u32 i = 0; i < many; ++i) CHECK(QueueUserWorkItem(item, &many, 0));
    CHECK(!WaitForSingleObject(event, 10000) && calls == many);

    void *pool = CreateThreadpool(0), *group = CreateThreadpoolCleanupGroup();
    CHECK(pool && group);
    SetThreadpoolThreadMaximum(pool, 2);
    struct { u32 version; void *pool, *group, *cleanup, *module, *activation, *finalize; u32 flags, priority, size; }
        env = {3, pool, group, (void *)cleanup, 0, 0, 0, 0, 1, sizeof env};
    calls = 0;
    void *w = CreateThreadpoolWork((void *)work, (void *)&calls, &env);
    CHECK(w);
    for (int i = 0; i < 50; ++i) SubmitThreadpoolWork(w);
    WaitForThreadpoolWorkCallbacks(w, 0);
    CHECK(calls == 50);
    SubmitThreadpoolWork(w);
    CloseThreadpoolCleanupGroupMembers(group, 0, (void *)&cleaned);
    CHECK(calls == 51 && cleaned == 1);
    CloseThreadpoolCleanupGroup(group);
    CloseThreadpool(pool);

    calls = 0;
    long long due = -10 * 10000;
    void *t = CreateThreadpoolTimer((void *)timer, &event, 0);
    CHECK(t);
    SetThreadpoolTimer(t, &due, 10, 0);
    CHECK(!WaitForSingleObject(event, 5000) && calls >= 3);
    SetThreadpoolTimer(t, 0, 0, 0);
    WaitForThreadpoolTimerCallbacks(t, 1);
    u32 now = calls;
    Sleep(60);
    CHECK(calls == now);
    CloseThreadpoolTimer(t);

    H target = CreateEventW(0, 0, 0, 0);
    t = CreateThreadpoolWait((void *)waited, &gate, 0);
    SetThreadpoolWait(t, target, &due);
    CHECK(!WaitForSingleObject(event, 5000) && result == 258);
    SetThreadpoolWait(t, target, 0);
    CHECK(WaitForSingleObject(event, 50) == 258 && SetEvent(target));
    CHECK(!WaitForSingleObject(event, 5000) && !result);
    WaitForThreadpoolWaitCallbacks(t, 1);
    CloseThreadpoolWait(t);

    H queue = CreateTimerQueue(), id = 0;
    calls = 0;
    CHECK(queue && CreateTimerQueueTimer(&id, queue, queued, (void *)&calls, 1, 5, 0));
    CHECK(!WaitForSingleObject(event, 5000) && !WaitForSingleObject(event, 5000));
    CHECK(!DeleteTimerQueueTimer(0, id, 0) && GetLastError() == 6); // of another queue
    CHECK(DeleteTimerQueueTimer(queue, id, (H)-1) && DeleteTimerQueueEx(queue, (H)-1));
    CHECK(!DeleteTimerQueueEx(queue, 0) && !CreateTimerQueueTimer(&id, queue, queued, (void *)&calls, 1, 0, 0));
    // The event of a deletion comes after the callback that still runs.
    WaitForSingleObject(event, 0);
    gate = CreateEventW(0, 1, 0, 0);
    queue = CreateTimerQueue();
    CHECK(CreateTimerQueueTimer(&id, queue, queued, (void *)&calls, 1, 0, 0) && !WaitForSingleObject(event, 5000));
    CHECK(!DeleteTimerQueueEx(queue, target) && GetLastError() == 997 && WaitForSingleObject(target, 50) == 258);
    CHECK(SetEvent(gate) && !WaitForSingleObject(target, 5000));
    H least = 0, most = 0, own = GetCurrentProcess();
    CHECK(GetProcessWorkingSetSize(own, &least, &most) && least && least < most);
    CHECK(SetProcessWorkingSetSize(own, least + 4096, most * 2) && SetProcessWorkingSetSize(own, (H)-1, (H)-1));
    H low = 0, high = 0;
    CHECK(GetProcessWorkingSetSize(own, &low, &high) && low == least + 4096 && high == most * 2);
    CHECK(!SetProcessWorkingSetSize(own, high, low) && GetLastError() == 87);
    ExitProcess(0);
}
