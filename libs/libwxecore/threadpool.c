// SPDX-License-Identifier: MIT
// Work objects of both widths. The pool retains its event until its final worker
// and work object have both gone away. Never run user code under the lock.
#include "win32/dispatcher.h"
typedef DispatchHandle Handle;
typedef u32(__stdcall *Worker)(void *);
DISPATCH_IMPORT Handle __stdcall CreateThread(const u32 *, uintptr_t, Worker, void *, u32, u32 *);
DISPATCH_IMPORT Handle __stdcall CreateEventW(const u32 *, int, int, const u16 *);
DISPATCH_IMPORT int __stdcall SetEvent(Handle);
DISPATCH_IMPORT int __stdcall ResetEvent(Handle);
DISPATCH_IMPORT Handle __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(Handle, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(Handle, u32, void *);

typedef struct Pool {
    Handle wake;
    u32 min, max, threads, busy, members, cursor;
    int closed;
} Pool;
typedef struct {
    int used, draining;
} Group;
typedef struct Work Work;
typedef void(__stdcall *WorkProc)(void *, void *, Work *);
typedef void(__stdcall *Cleanup)(void *, void *);
typedef void(__stdcall *Finalize)(void *, void *);
typedef struct {
    u32 version;
    Pool *pool;
    Group *group;
    Cleanup cleanup;
    void *module, *activation;
    Finalize finalize;
    u32 flags, priority, size;
} Environment;
_Static_assert(sizeof(Environment) == (sizeof(void *) == 8 ? 72 : 40), "TP_CALLBACK_ENVIRON_V3");
struct Work {
    Pool *pool;
    Group *group;
    WorkProc callback;
    Cleanup cleanup;
    Finalize finalize;
    void *context;
    Handle idle;
    u32 pending, running, waiters;
    int closed;
    // Timer and wait objects are work objects that the scheduler submits.
    int kind, armed;
    u32 period, result;
    uint64_t due;
    Handle target;
};
enum { WORK, TIMER, WAIT, SIMPLE };
typedef void(__stdcall *WaitProc)(void *, void *, Work *, u32);
typedef void(__stdcall *SimpleProc)(void *, void *);
// Actions that a callback requests for the moment it returns.
typedef struct {
    Work *work;
    Handle event;
    uintptr_t module;
    void *section;
} Instance;
DISPATCH_IMPORT int __stdcall FreeLibrary(uintptr_t);
DISPATCH_IMPORT void __stdcall LeaveCriticalSection(void *);

enum { NPOOL = 32, NGROUP = 64, NWORK = 1024 };
static Pool pools[NPOOL]; // slot zero is the default process pool
static Group groups[NGROUP];
static Work works[NWORK];
static u32 lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(0);
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }
#define SLOT(a, p)                                                                                           \
    ((uintptr_t)(p) - (uintptr_t)(a) < sizeof(a) && ((uintptr_t)(p) - (uintptr_t)(a)) % sizeof(*(a)) == 0)
static int valid(Pool *p) { return SLOT(pools, p) && p->wake && !p->closed; }
static int available(Work *w) {
    return SLOT(works, w) && w->pool && !w->closed && (!w->group || !w->group->draining);
}
static int init_pool(Pool *p) {
    p->max = 500;
    p->wake = CreateEventW(NULL, 0, 0, NULL);
    return p->wake != 0;
}
static void release_pool(Pool *p) {
    if (!p->closed || p->members)
        return;
    if (p->threads)
        SetEvent(p->wake);
    else {
        dispatch_close(p->wake);
        *p = (Pool){0};
    }
}
static void settle(Work *w) {
    if (w->running || w->pending)
        return;
    SetEvent(w->idle);
    if (!w->closed || w->waiters)
        return;
    Pool *p = w->pool;
    dispatch_close(w->idle);
    *w = (Work){0};
    --p->members;
    release_pool(p);
}
static Work *next(Pool *p) {
    for (u32 i = 0; i < NWORK; ++i) {
        u32 slot = (p->cursor + i) % NWORK;
        Work *w = &works[slot];
        if (w->pool == p && w->pending) {
            p->cursor = (slot + 1) % NWORK;
            return w;
        }
    }
    return NULL;
}
static int start(Pool *p);
static u32 __stdcall run(void *arg) {
    Pool *p = arg;
    int timeout = 0;
    enter();
    for (;;) {
        if ((p->closed && !p->members) || p->threads > p->max)
            break;
        Work *w = next(p);
        if (!w) {
            if (timeout && p->threads > p->min)
                break;
            u32 delay = p->threads > p->min ? 2000 : UINT32_MAX;
            leave();
            timeout = dispatch_wait(p->wake, delay) == 258;
            enter();
            continue;
        }
        timeout = 0;
        --w->pending;
        ++w->running;
        ++p->busy;
        // A burst can arrive before the first worker has entered the pool.
        // Grow on dequeue as well, so a blocking callback cannot strand it.
        for (u32 i = 0; i < NWORK; ++i) {
            if (works[i].pool != p || !works[i].pending)
                continue;
            if (p->threads > p->busy)
                SetEvent(p->wake);
            else if (p->threads < p->max)
                start(p);
            break;
        }
        leave();
        // Each invocation has a distinct callback-instance lifetime.
        Instance instance = {.work = w};
        if (w->kind == WAIT)
            ((WaitProc)(void *)w->callback)(&instance, w->context, w, w->result);
        else if (w->kind == SIMPLE)
            ((SimpleProc)(void *)w->callback)(&instance, w->context);
        else
            w->callback(&instance, w->context, w);
        if (w->finalize)
            w->finalize(&instance, w->context);
        if (instance.section)
            LeaveCriticalSection(instance.section);
        if (instance.event)
            SetEvent(instance.event);
        if (instance.module)
            FreeLibrary(instance.module);
        enter();
        --p->busy;
        --w->running;
        settle(w);
    }
    --p->threads;
    if (p->threads)
        SetEvent(p->wake);
    release_pool(p);
    leave();
    return 0;
}
static int start(Pool *p) {
    Handle h = CreateThread(NULL, 0, run, p, 0, NULL);
    if (!h)
        return 0;
    ++p->threads;
    dispatch_close(h);
    return 1;
}
WIN(CreateThreadpool, 4) Pool *CreateThreadpool(void *reserved) {
    if (reserved) {
        SetLastError(87);
        return NULL;
    }
    enter();
    for (u32 i = 1; i < NPOOL; ++i) {
        if (pools[i].wake)
            continue;
        Pool *p = init_pool(&pools[i]) ? &pools[i] : NULL;
        leave();
        return p;
    }
    leave();
    SetLastError(8);
    return NULL;
}
WIN(SetThreadpoolThreadMinimum, 8) int SetThreadpoolThreadMinimum(Pool *p, u32 count) {
    enter();
    if (!valid(p) || count > p->max) {
        leave();
        SetLastError(87);
        return 0;
    }
    while (p->threads < count) {
        if (!start(p)) {
            leave();
            return 0;
        }
    }
    if (count < p->min)
        SetEvent(p->wake);
    p->min = count;
    leave();
    return 1;
}
WIN(SetThreadpoolThreadMaximum, 8) void SetThreadpoolThreadMaximum(Pool *p, u32 count) {
    enter();
    if (valid(p) && count && count >= p->min) {
        p->max = count;
        if (p->threads > count)
            SetEvent(p->wake);
    } else
        SetLastError(87);
    leave();
}
WIN(CloseThreadpool, 4) void CloseThreadpool(Pool *p) {
    enter();
    if (valid(p) && p != pools) {
        p->closed = 1;
        release_pool(p);
    }
    leave();
}
WIN(CreateThreadpoolCleanupGroup, 0) Group *CreateThreadpoolCleanupGroup(void) {
    enter();
    for (u32 i = 0; i < NGROUP; ++i) {
        if (groups[i].used)
            continue;
        groups[i].used = 1;
        leave();
        return &groups[i];
    }
    leave();
    SetLastError(8);
    return NULL;
}
WIN(CreateThreadpoolWork, 12) Work *CreateThreadpoolWork(WorkProc fn, void *ctx, const Environment *env) {
    if (!fn || (env && env->version != 1 && env->version != 3)) {
        SetLastError(87);
        return NULL;
    }
    Pool *p = env && env->pool ? env->pool : pools;
    Group *g = env ? env->group : NULL;
    enter();
    if (p == pools && !p->wake && !init_pool(p)) {
        leave();
        return NULL;
    }
    if (!valid(p) || (g && (!SLOT(groups, g) || !g->used || g->draining))) {
        leave();
        SetLastError(87);
        return NULL;
    }
    for (u32 i = 0; i < NWORK; ++i) {
        Work *w = &works[i];
        if (w->pool)
            continue;
        Handle idle = CreateEventW(NULL, 1, 1, NULL);
        if (!idle) {
            leave();
            return NULL;
        }
        *w = (Work){.pool = p,
                    .group = g,
                    .callback = fn,
                    .context = ctx,
                    .idle = idle,
                    .cleanup = env ? env->cleanup : NULL,
                    .finalize = env ? env->finalize : NULL};
        ++p->members;
        leave();
        return w;
    }
    leave();
    SetLastError(8);
    return NULL;
}
static int submit(Work *w) {
    Pool *p = w->pool;
    if (p->threads == p->busy && p->threads < p->max && !start(p) && !p->threads)
        return 0;
    if (!w->pending && !w->running)
        ResetEvent(w->idle);
    ++w->pending;
    SetEvent(p->wake);
    return 1;
}
WIN(SubmitThreadpoolWork, 4) void SubmitThreadpoolWork(Work *w) {
    enter();
    int ok = available(w) && w->kind == WORK;
    if (ok)
        submit(w);
    leave();
    if (!ok)
        SetLastError(87);
}
static void wait_work(Work *w, int cancel) {
    if (cancel)
        w->pending = 0;
    if (!w->running && !w->pending) {
        settle(w);
        return;
    }
    ++w->waiters;
    leave();
    dispatch_wait(w->idle, UINT32_MAX);
    enter();
    --w->waiters;
    settle(w);
}
WIN(WaitForThreadpoolWorkCallbacks, 8) void WaitForThreadpoolWorkCallbacks(Work *w, int cancel) {
    enter();
    if (available(w))
        wait_work(w, cancel);
    leave();
}
WIN(CloseThreadpoolWork, 4) void CloseThreadpoolWork(Work *w) {
    enter();
    if (available(w)) {
        w->closed = 1;
        w->armed = 0;
        w->group = NULL;
        settle(w);
    }
    leave();
}
// The flags only choose a kind of worker. Every thread has the identity of
// its process, so WT_TRANSFER_IMPERSONATION needs no further action.
typedef struct {
    Worker function;
    void *context;
} Item;
static void __stdcall run_item(void *instance, void *context, Work *w) {
    (void)instance;
    Item item = *(Item *)context;
    HeapFree(GetProcessHeap(), 0, context);
    item.function(item.context);
    CloseThreadpoolWork(w);
}
WIN(QueueUserWorkItem, 12) int QueueUserWorkItem(Worker function, void *context, u32 flags) {
    (void)flags;
    if (!function) {
        SetLastError(87);
        return 0;
    }
    Item *item = HeapAlloc(GetProcessHeap(), 0, sizeof *item);
    if (!item) {
        SetLastError(8);
        return 0;
    }
    *item = (Item){function, context};
    Work *w = CreateThreadpoolWork(run_item, item, NULL);
    if (!w) {
        HeapFree(GetProcessHeap(), 0, item);
        return 0;
    }
    SubmitThreadpoolWork(w);
    return 1;
}
// TRUE while the pool can still serve other callbacks.
WIN(CallbackMayRunLong, 4) int CallbackMayRunLong(void *instance) {
    (void)instance;
    enter();
    int spare = pools->busy < pools->max;
    leave();
    return spare;
}
WIN(CloseThreadpoolCleanupGroupMembers, 12) void CloseThreadpoolCleanupGroupMembers(Group *g, int cancel, void *ctx) {
    enter();
    if (!SLOT(groups, g) || !g->used || g->draining) {
        leave();
        return;
    }
    g->draining = 1;
    // Cancel across the whole group before waiting for any running member.
    for (u32 i = 0; i < NWORK; ++i) {
        if (works[i].group != g)
            continue;
        works[i].armed = 0;
        if (cancel)
            works[i].pending = 0;
    }
    for (u32 i = 0; i < NWORK; ++i) {
        Work *w = &works[i];
        if (w->group != g)
            continue;
        wait_work(w, 0);
        // A simple callback releases itself after its last run.
        if (w->group != g)
            continue;
        Cleanup cleanup = w->cleanup;
        void *object = w->context;
        w->closed = 1;
        w->group = NULL;
        settle(w);
        if (cleanup) {
            leave();
            cleanup(object, ctx);
            enter();
        }
    }
    g->draining = 0;
    leave();
}
WIN(CloseThreadpoolCleanupGroup, 4) void CloseThreadpoolCleanupGroup(Group *g) {
    enter();
    if (SLOT(groups, g) && g->used && !g->draining) {
        for (u32 i = 0; i < NWORK; ++i) {
            if (works[i].group == g) {
                leave();
                SetLastError(170);
                return;
            }
        }
        g->used = 0;
    }
    leave();
}

#include "threadpool_timer.h"

#ifndef _M_IX86 // which has them in win32/async32.c
// A registration owns one wait worker. The caller retains the target and
// completion handles. A one-shot worker can exit before it is unregistered.
typedef void (*WaitCallback)(void *, unsigned char);
typedef struct {
    Handle id, target, stop, thread, completion;
    WaitCallback callback;
    void *context;
    u32 timeout, tid;
    int once, running, cancelled;
} Registration;
static Registration registrations[64];
static u32 generation;
DISPATCH_IMPORT u32 GetCurrentThreadId(void);

static u32 watch(void *arg) {
    Registration *r = arg;
    enter();
    Handle handles[2] = {r->stop, r->target};
    while (!r->cancelled) {
        leave();
        u32 status = WaitForMultipleObjectsEx(2, handles, 0, r->timeout, 0);
        enter();
        if (r->cancelled || (status != 1 && status != 0x81 && status != 258))
            break;
        r->running = 1;
        leave();
        r->callback(r->context, status == 258);
        enter();
        r->running = 0;
        if (r->once)
            break;
    }
    // Asynchronous cancellation during a callback transfers ownership
    // of both private handles to the worker until the callback returns.
    if (r->cancelled && !r->thread) {
        dispatch_close(r->stop);
        if (r->completion)
            SetEvent(r->completion);
        *r = (Registration){0};
    }
    leave();
    return 0;
}

__declspec(dllexport) int RegisterWaitForSingleObject(Handle *out, Handle target, WaitCallback callback,
                                                      void *context, u32 timeout, u32 flags) {
    if (!out || !callback || !target || target == UINTPTR_MAX || (flags & ~0x1cu)) {
        SetLastError(87);
        return 0;
    }
    enter();
    for (u32 i = 0; i < 64; ++i) {
        Registration *r = &registrations[i];
        if (r->id)
            continue;
        Handle stop = CreateEventW(NULL, 1, 0, NULL);
        if (!stop) {
            leave();
            return 0;
        }
        Handle id = 0x5f00000000ull | ((++generation & 0x3ffffu) << 6) | i;
        *r = (Registration){.id = id, .target = target, .stop = stop, .callback = callback,
                            .context = context, .timeout = timeout, .once = !!(flags & 8)};
        r->thread = CreateThread(NULL, 0, watch, r, 0, &r->tid);
        if (!r->thread) {
            dispatch_close(stop);
            *r = (Registration){0};
            leave();
            SetLastError(8);
            return 0;
        }
        *out = id;
        leave();
        return 1;
    }
    leave();
    SetLastError(8);
    return 0;
}

__declspec(dllexport) int UnregisterWaitEx(Handle id, Handle completion) {
    Registration *r = &registrations[id & 63];
    enter();
    if (!id || r->id != id || r->cancelled) {
        leave();
        SetLastError(6);
        return 0;
    }
    if (completion == UINTPTR_MAX && r->running && GetCurrentThreadId() == r->tid) {
        leave();
        SetLastError(1131); // ERROR_POSSIBLE_DEADLOCK
        return 0;
    }
    r->cancelled = 1;
    SetEvent(r->stop);
    Handle thread = r->thread;
    if (r->running && completion != UINTPTR_MAX) {
        r->completion = completion;
        r->thread = 0;
        leave();
        dispatch_close(thread);
        SetLastError(997);
        return 0;
    }
    leave();
    // Drain any last object poll before the caller can close its handle.
    u32 status = dispatch_wait(thread, UINT32_MAX);
    dispatch_close(thread);
    enter();
    dispatch_close(r->stop);
    *r = (Registration){0};
    leave();
    if (status)
        return 0;
    return !completion || completion == UINTPTR_MAX || SetEvent(completion);
}
__declspec(dllexport) int UnregisterWait(Handle id) {
    return UnregisterWaitEx(id, 0);
}
#endif
