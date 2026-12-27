// SPDX-License-Identifier: MIT
#include "async.h"
#include "web_ids.h"
__declspec(dllimport) uintptr_t CreateThread(void *, size_t, u32 (*)(void *), void *, u32, u32 *);
__declspec(dllimport) int CloseHandle(uintptr_t);
__declspec(dllimport) void Sleep(u32);
u32 CoInitializeEx(void *, u32);
void CoUninitialize(void);
u32 WindowsDeleteString(void *);
u32 WindowsDuplicateString(void *, void **);

static void lock(RtAsync *a) {
    while (__atomic_exchange_n(&a->lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock(RtAsync *a) { __atomic_store_n(&a->lock, 0, __ATOMIC_RELEASE); }
static int is_text(const RtAsync *a);
static int is_number(const RtAsync *a);
static int is_answer(const RtAsync *a);
static void discard(const RtAsync *a, void *object) {
    if (is_text(a)) WindowsDeleteString(object);
    else rt_drop(object);
}
int rt_canceled(RtAsync *a) { return __atomic_load_n(&a->state, __ATOMIC_ACQUIRE) == RT_CANCELED; }

// The handler runs once, without the lock: it may ask for the results.
static void tell(RtAsync *a) {
    lock(a);
    u32 state = a->state;
    void *handler = state != RT_RUNNING && a->handler && !a->told ? a->handler : NULL;
    if (handler) {
        a->told = 1;
        rt_keep(handler);
    }
    unlock(a);
    if (!handler) return;
    ((u32 (*)(void *, void *, u32))(*(void *const *const *)handler)[3])(handler, &a->base.face[0], state);
    rt_drop(handler);
}
static void run(RtAsync *a) {
    u32 error = rt_canceled(a) ? RT_ABORTED : a->work(a);
    lock(a);
    if (a->state == RT_RUNNING) {
        a->error = error;
        a->state = error ? RT_FAILED : RT_COMPLETED;
    }
    unlock(a);
    tell(a);
}
static u32 thread(void *parameter) {
    RtAsync *a = parameter;
    u32 apartment = CoInitializeEx(NULL, 0);
    run(a);
    rt_release(&a->base.face[0]);
    if (!(apartment >> 31)) CoUninitialize();
    return 0;
}
u32 rt_start(RtAsync *a, int may_block, void **out) {
    *out = &a->base.face[0];
    if (!may_block) {
        run(a);
        return 0;
    }
    rt_retain(&a->base.face[0]);
    uintptr_t h = CreateThread(NULL, 0, thread, a, 0, NULL);
    if (h) {
        CloseHandle(h);
        return 0;
    }
    rt_release(&a->base.face[0]);
    rt_release(&a->base.face[0]);
    *out = NULL;
    return RT_MEMORY;
}
static void async_drop(RtObject *o) {
    RtAsync *a = (RtAsync *)o;
    if (a->clean) a->clean(a);
    if (a->object) discard(a, a->object);
    rt_drop(a->handler);
    rt_drop(a->progress);
}
u32 rt_wait(void *operation, RtAsync *outer, void *result) {
    void *info;
    u32 e = rt_ask(operation, &id_IAsyncInfo, &info);
    if (e) return e;
    void *const *methods = *(void *const *const *)info;
    for (u32 state = RT_RUNNING; !e;) {
        e = ((u32 (*)(void *, u32 *))methods[7])(info, &state);
        if (e || state != RT_RUNNING) break;
        if (outer && rt_canceled(outer)) {
            ((u32 (*)(void *))methods[9])(info);
            e = RT_ABORTED;
        } else Sleep(1);
    }
    rt_drop(info);
    return e ? e : ((u32 (*)(void *, void *))(*(void *const *const *)operation)[10])(operation, result);
}
#define SELF(f) ((RtAsync *)(f)->owner)

static u32 set_slot(RtAsync *a, void **slot, void *handler) {
    rt_keep(handler);
    lock(a);
    void *old = *slot;
    *slot = handler;
    unlock(a);
    rt_drop(old);
    return 0;
}
static u32 get_slot(RtAsync *a, void **slot, void **out) {
    if (!out) return RT_POINTER;
    lock(a);
    rt_keep(*out = *slot);
    unlock(a);
    return 0;
}
static u32 set_completed(RtFace *f, void *handler) {
    RtAsync *a = SELF(f);
    if (a->handler) return 0x80000018u; // E_ILLEGAL_DELEGATE_ASSIGNMENT
    set_slot(a, &a->handler, handler);
    tell(a);
    return 0;
}
static u32 get_completed(RtFace *f, void **out) { return get_slot(SELF(f), &SELF(f)->handler, out); }
static u32 set_progress(RtFace *f, void *handler) { return set_slot(SELF(f), &SELF(f)->progress, handler); }
static u32 get_progress(RtFace *f, void **out) { return get_slot(SELF(f), &SELF(f)->progress, out); }
static u32 ready(RtAsync *a) {
    u32 state = __atomic_load_n(&a->state, __ATOMIC_ACQUIRE);
    return state == RT_COMPLETED ? 0 : state == RT_RUNNING ? RT_CALL : state == RT_CANCELED ? RT_ABORTED : a->error;
}
static u32 results(RtFace *f, void **out) {
    RtAsync *a = SELF(f);
    if (!out) return RT_POINTER;
    int wide = a->base.type->faces[0].id == &id_AsyncCount;
    if (!is_number(a)) *out = NULL;
    u32 e = ready(a);
    if (e) return e;
    if (is_number(a)) {
        if (is_answer(a)) *(u8 *)out = a->number != 0; // a boolean is one byte
        else if (wide) *(uint64_t *)out = a->number;
        else *(u32 *)out = (u32)a->number;
        return 0;
    }
    if (is_text(a)) return WindowsDuplicateString(a->object, out);
    rt_keep(*out = a->object);
    return 0;
}
static u32 info_id(RtFace *f, u32 *out) {
    if (!out) return RT_POINTER;
    *out = (u32)((uintptr_t)f->owner >> 4) | 1;
    return 0;
}
static u32 info_state(RtFace *f, u32 *out) {
    if (!out) return RT_POINTER;
    *out = __atomic_load_n(&SELF(f)->state, __ATOMIC_ACQUIRE);
    return 0;
}
static u32 info_error(RtFace *f, u32 *out) {
    if (!out) return RT_POINTER;
    u32 e = ready(SELF(f));
    *out = e == RT_CALL ? 0 : e;
    return 0;
}
static u32 info_cancel(RtFace *f) {
    RtAsync *a = SELF(f);
    lock(a);
    int stopped = a->state == RT_RUNNING;
    if (stopped) a->state = RT_CANCELED;
    unlock(a);
    if (stopped) {
        if (a->stop) a->stop(a);
        tell(a);
    }
    return 0;
}
static u32 info_close(RtFace *f) { return ready(SELF(f)) == RT_CALL ? RT_CALL : 0; }

static void *const plain[] = {RT_BASE, (void *)set_completed, (void *)get_completed, (void *)results};
static void *const stepped[] = {RT_BASE, (void *)set_progress, (void *)get_progress,
                                (void *)set_completed, (void *)get_completed, (void *)results};
static void *const info[] = {RT_BASE, (void *)info_id, (void *)info_state, (void *)info_error,
                             (void *)info_cancel, (void *)info_close};
#define STEPPED(id) {L"Windows.Foundation.IAsyncOperationWithProgress`2", sizeof(RtAsync), 2, \
    {{&id, stepped}, {&id_IAsyncInfo, info}}, async_drop}
static const RtClass classes[RT_KINDS] = {
    [RT_RESPONSE] = STEPPED(id_AsyncResponse), [RT_TEXT] = STEPPED(id_AsyncText),
    [RT_BUFFER] = STEPPED(id_AsyncBuffer),     [RT_STREAM] = STEPPED(id_AsyncStream),
    [RT_COUNT] = STEPPED(id_AsyncCount),       [RT_READ] = STEPPED(id_AsyncRead),
    [RT_ANSWER] = {L"Windows.Foundation.IAsyncOperation`1", sizeof(RtAsync), 2,
                   {{&id_AsyncAnswer, plain}, {&id_IAsyncInfo, info}}, async_drop},
    [RT_LOAD] = {L"Windows.Foundation.IAsyncOperation`1", sizeof(RtAsync), 2,
                 {{&id_AsyncLoad, plain}, {&id_IAsyncInfo, info}}, async_drop},
};
static int is_text(const RtAsync *a) { return a->base.type == &classes[RT_TEXT]; }
static int is_number(const RtAsync *a) {
    return a->base.type == &classes[RT_LOAD] || a->base.type == &classes[RT_COUNT] || is_answer(a);
}
static int is_answer(const RtAsync *a) { return a->base.type == &classes[RT_ANSWER]; }
RtAsync *rt_async(RtResult kind, RtWork work) {
    RtAsync *a = (RtAsync *)rt_new(&classes[kind]);
    if (a) a->work = work;
    return a;
}
