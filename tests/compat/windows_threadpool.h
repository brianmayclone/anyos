// SPDX-License-Identifier: MIT
// Win64 custom pools must serialize callbacks at max=1 and drain groups.
typedef struct {
    uintptr_t started, resume;
    volatile unsigned calls, cleanups, failed;
} PoolTest;
static void pool_work(void *instance, void *ctx, void *work) {
    PoolTest *t = ctx;
    if (!instance || !work)
        t->failed = 1;
    if (__atomic_add_fetch(&t->calls, 1, __ATOMIC_SEQ_CST) == 1) {
        SetEvent(t->started);
        if (WaitForSingleObject(t->resume, 5000))
            t->failed = 1;
    }
}
static void pool_cleanup(void *ctx, void *cookie) {
    PoolTest *t = ctx;
    if (cookie != t)
        t->failed = 1;
    ++t->cleanups;
}
static int test_threadpool(void) {
    uintptr_t mod = GetModuleHandleA("kernel32.dll");
#define TP(ret, fn, args)                                                                                    \
    ret(*fn) args = GetProcAddress(mod, #fn);                                                                \
    if (!fn)                                                                                                 \
    return 0
    TP(void *, CreateThreadpool, (void *));
    TP(void, SetThreadpoolThreadMaximum, (void *, unsigned));
    TP(int, SetThreadpoolThreadMinimum, (void *, unsigned));
    TP(void *, CreateThreadpoolCleanupGroup, (void));
    TP(void *, CreateThreadpoolWork, (void (*)(void *, void *, void *), void *, void *));
    TP(void, SubmitThreadpoolWork, (void *));
    TP(void, WaitForThreadpoolWorkCallbacks, (void *, int));
    TP(void, CloseThreadpoolWork, (void *));
    TP(void, CloseThreadpoolCleanupGroupMembers, (void *, int, void *));
    TP(void, CloseThreadpoolCleanupGroup, (void *));
    TP(void, CloseThreadpool, (void *));
#undef TP
    void *pool = CreateThreadpool(NULL);
    if (!pool || !SetThreadpoolThreadMinimum(pool, 0))
        return 0;
    SetThreadpoolThreadMaximum(pool, 1);
    if (!SetThreadpoolThreadMinimum(pool, 1))
        return 0;
    void *group = CreateThreadpoolCleanupGroup();
    uintptr_t env[9] = {3, (uintptr_t)pool,    (uintptr_t)group, (uintptr_t)pool_cleanup, 0, 0,
                        0, (uintptr_t)1 << 32, sizeof(env)};
    PoolTest t;
    t.started = CreateEventExW(NULL, NULL, 0, 0x1f0003);
    t.resume = CreateEventExW(NULL, NULL, 0, 0x1f0003);
    t.calls = t.cleanups = t.failed = 0;
    void *a = CreateThreadpoolWork(pool_work, &t, env);
    void *b = CreateThreadpoolWork(pool_work, &t, env);
    if (!a || !b || !group || !t.started || !t.resume)
        return 0;
    SubmitThreadpoolWork(a);
    if (WaitForSingleObject(t.started, 5000))
        return 0;
    SubmitThreadpoolWork(b);
    WaitForThreadpoolWorkCallbacks(b, 1);
    SetEvent(t.resume);
    WaitForThreadpoolWorkCallbacks(a, 0);
    if (t.calls != 1 || t.failed)
        return 0;
    CloseThreadpoolWork(a);
    for (unsigned i = 0; i < 8; ++i)
        SubmitThreadpoolWork(b);
    CloseThreadpoolCleanupGroupMembers(group, 0, &t);
    if (t.calls != 9 || t.cleanups != 1 || t.failed)
        return 0;
    // A second worker must be able to make progress while the first waits.
    SetThreadpoolThreadMaximum(pool, 2);
    t.calls = 0;
    a = CreateThreadpoolWork(pool_work, &t, env);
    b = CreateThreadpoolWork(pool_work, &t, env);
    if (!a || !b)
        return 0;
    SubmitThreadpoolWork(a);
    if (WaitForSingleObject(t.started, 5000))
        return 0;
    SubmitThreadpoolWork(b);
    WaitForThreadpoolWorkCallbacks(b, 0);
    if (t.calls != 2 || t.failed)
        return 0;
    SetEvent(t.resume);
    CloseThreadpoolCleanupGroupMembers(group, 0, &t);
    CloseThreadpoolCleanupGroup(group);
    CloseThreadpool(pool);
    CloseHandle(t.started);
    CloseHandle(t.resume);
    return t.calls == 2 && t.cleanups == 3 && !t.failed;
}
