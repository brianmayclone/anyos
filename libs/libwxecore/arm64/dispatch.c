// SPDX-License-Identifier: MIT
// Native ARM64 WXE exception dispatch. A search observes the fault context.
// A separate walk runs terminations only after a target has been chosen.
#include "seh.h"
#define EXPORT __declspec(dllexport)
#define NORETURN __declspec(noreturn)
#define TO_CALL 0x20000000u
#define NONCONTINUABLE 1
#define UNWINDING 2
#define EXIT_UNWIND 4
#define TARGET_UNWIND 32
#define MAX_VEH 32

extern U32 NtContinue(Context *, U32);
extern U32 NtRaiseException(Record *, Context *, U32);
extern U32 NtTerminateProcess(void *, U32);
extern void RtlCaptureContext(Context *);
extern U64 wxe_funclet(void *, void *, void *, Context *, U64 *);

typedef struct { Record *record; Context *context; } ExceptionPointers;
typedef int (*Vector)(ExceptionPointers *);
typedef struct { Vector fn; U64 id; } Slot;
typedef struct { Slot slots[MAX_VEH]; U32 count; } List;
static List handlers, continuations;
static Vector top_filter;
EXPORT Vector WxeSetUnhandledExceptionFilter(Vector next) {
    return __atomic_exchange_n(&top_filter, next, __ATOMIC_ACQ_REL);
}
EXPORT int WxeUnhandledExceptionFilter(ExceptionPointers *info) {
    Vector fn = __atomic_load_n(&top_filter, __ATOMIC_ACQUIRE);
    return fn && info && info->record && info->context ? fn(info) : 0;
}

static U64 sequence;
static U8 busy;

static void lock(void) {
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) __asm__ volatile("yield");
}
static void unlock(void) { __atomic_clear(&busy, __ATOMIC_RELEASE); }

static void *add(List *list, U32 first, Vector fn) {
    if (!fn || !wxe_executable((U64)fn)) return 0;
    lock();
    if (list->count == MAX_VEH) { unlock(); return 0; }
    U32 i = first ? 0 : list->count;
    for (U32 j = list->count; j > i; j--) list->slots[j] = list->slots[j - 1];
    list->count++;
    U64 id = ++sequence;
    list->slots[i] = (Slot){fn, id};
    unlock();
    return (void *)id;
}

static U32 remove_slot(List *list, void *token) {
    lock();
    for (U32 i = 0; i < list->count; i++) {
        if (list->slots[i].id != (U64)token) continue;
        list->count--;
        for (; i < list->count; i++) list->slots[i] = list->slots[i + 1];
        unlock();
        return 1;
    }
    unlock();
    return 0;
}

EXPORT void *RtlAddVectoredExceptionHandler(U32 first, Vector fn) { return add(&handlers, first, fn); }
EXPORT void *RtlAddVectoredContinueHandler(U32 first, Vector fn) { return add(&continuations, first, fn); }
EXPORT U32 RtlRemoveVectoredExceptionHandler(void *p) { return remove_slot(&handlers, p); }
EXPORT U32 RtlRemoveVectoredContinueHandler(void *p) { return remove_slot(&continuations, p); }

static int notify(List *list, Record *r, Context *ctx) {
    ExceptionPointers args = {r, ctx};
    // A handler may register or remove a handler, including itself.
    U64 ids[MAX_VEH];
    lock();
    U32 n = list->count;
    for (U32 i = 0; i < n; i++) ids[i] = list->slots[i].id;
    unlock();
    for (U32 i = 0; i < n; i++) {
        Vector fn = 0;
        lock();
        for (U32 j = 0; j < list->count; j++) {
            if (list->slots[j].id == ids[i]) { fn = list->slots[j].fn; break; }
        }
        unlock();
        if (fn && wxe_executable((U64)fn) && fn(&args) == -1) return 1;
    }
    return 0;
}

static NORETURN void terminate(U32 status) {
    NtTerminateProcess((void *)-1, status);
    __builtin_trap();
}

static NORETURN void unhandled(Record *r, Context *ctx) {
    U32 status = NtRaiseException(r, ctx, 0);
    terminate(status ? status : r->code);
}

EXPORT NORETURN void RtlRestoreContext(Context *ctx, Record *record) {
    (void)record;
    Bounds stack = wxe_stack();
    if (!ctx || ctx->sp < stack.low || ctx->sp > stack.high ||
        (ctx->sp & 15) || !wxe_executable(ctx->pc)) terminate(0xc0000028);
    ctx->flags &= ~TO_CALL;
    terminate(NtContinue(ctx, 0));
}

NORETURN void wxe_raise(Record *r, Context *ctx) {
    if (r->count > 15) terminate(0xc000000d);
    terminate(NtRaiseException(r, ctx, 1));
}

typedef struct CxxTarget CxxTarget;
typedef struct Dispatch Dispatch;
typedef int (*Routine)(Record *, U64, Context *, Dispatch *);
struct Dispatch {
    U64 pc, base;
    Function *function;
    U64 establisher, target;
    Context *context;
    Routine handler;
    const U8 *data;
    void *history;
    U32 scope;
    U8 unwound, pad[3];
    U64 *nonvolatile;
    // Private extension after the native ARM64 DISPATCHER_CONTEXT.
    CxxTarget *selected;
    int override, state;
    U64 root;
};
_Static_assert(__builtin_offsetof(Dispatch, nonvolatile) == 80, "ARM64 dispatcher");
typedef struct { U32 start, end, handler, target; } Scope;
typedef struct { U64 frame, pc, value; void *history; CxxTarget *selected; } Destination;

static NORETURN void transfer(Record *, Context *, Destination);

#include "cxxhandler.h"

EXPORT int __C_specific_handler(Record *record, U64 frame, Context *origin, Dispatch *d) {
    if (!d || !d->context || !d->data || !origin || !record) return 1;
    U64 pc = d->pc - (d->unwound ? 4 : 0);
    Image img;
    if (!wxe_image(pc, &img) || img.base != d->base ||
        !wxe_span(&img, (U64)d->data, 4, 0)) return 1;
    U32 count = *(const U32 *)d->data;
    if (count > 4096 || !wxe_span(&img, (U64)d->data, 4 + count * sizeof(Scope), 0)) return 1;
    const Scope *table = (const Scope *)(d->data + 4);
    U64 pos = pc - d->base;
    for (U32 i = d->scope; i < count; i++) {
        Scope s = table[i];
        if (s.start >= s.end || s.end > img.size || pos < s.start || pos >= s.end) continue;
        d->scope = i + 1;
        U64 callback = d->base + s.handler;
        if (!(s.target && s.handler == 1) && !wxe_span(&img, callback, 4, 1)) return 1;
        void *fp = (void *)d->context->x[29];
        if (record->flags & UNWINDING) {
            U64 dest = d->target - d->base;
            if (s.target || (dest >= s.start && dest < s.end)) continue;
            wxe_funclet((void *)1, fp, (void *)callback, d->context, 0);
        } else if (s.target) {
            ExceptionPointers args = {record, origin};
            int result = s.handler == 1 ? 1 : wxe_funclet(&args, fp, (void *)callback, d->context, 0);
            if (result < 0) return 0;
            if (result > 0) {
                U64 target = d->base + s.target;
                if (!wxe_span(&img, target, 4, 1)) return 1;
                transfer(record, origin, (Destination){frame, target, record->code, d->history, 0});
            }
        }
    }
    return 1;
}

// Do not consume the frame selected by a filter. A landing pad branches
// inside that frame and must see its original FP, SP and saved registers.
static __declspec(noinline) int walk(Record *r, Context *origin, const Destination *dest) {
    Context cursor = *origin;
    CatchScope *active = cxx_thread()->active;
    for (U32 depth = 0; depth < 512 && cursor.pc; depth++) {
        // When an exception escapes a catch, skip the dispatcher machinery
        // and continue in the logical caller after its already-consumed try.
        int crossed = active && cursor.pc == (U64)wxe_funclet_return &&
                      cursor.sp == active->callback_sp;
        int state = -1;
        if (crossed) {
            cursor = *active->resume;
            state = active->outer_state;
            if (dest) cxx_leave(active, r);
            active = active->parent;
        }
        Context before = cursor;
        int unwound = !!(before.flags & TO_CALL);
        U64 pc = before.pc - (unwound ? 4 : 0);
        Frame f;
        if (!wxe_step(pc, &cursor, &f, 0) || cursor.sp < before.sp ||
            (cursor.sp == before.sp && cursor.pc == before.pc)) return 0;
        int target = dest && dest->frame && dest->frame == f.result.frame;
        if (dest && dest->frame && f.result.frame > dest->frame) return 0;
        if (target) r->flags |= TARGET_UNWIND;
        if (f.result.handler) {
            U64 nv[19];
            for (int i = 0; i < 11; i++) nv[i] = before.x[19 + i];
            for (int i = 0; i < 8; i++) nv[11 + i] = before.v[8 + i].lo;
            Dispatch d = {
                .pc = before.pc, .base = f.image.base, .function = f.fn,
                .establisher = f.result.frame, .target = dest ? dest->pc : 0,
                .context = &before, .handler = (Routine)(f.image.base + f.result.handler),
                .data = f.result.data, .history = dest ? dest->history : 0,
                .unwound = unwound, .nonvolatile = nv,
                .selected = target ? dest->selected : 0,
                .override = crossed, .state = state, .root = active ? active->root : 0,
            };
            int code = d.handler(r, d.establisher, origin, &d);
            if (code == 0 && !dest) return 1;
            if (code != 1) return 0;
        }
        if (target) {
            if (dest->selected) cxx_enter(r, &before, dest->selected);
            // An SEH filter can also consume a C++ exception.
            if (r->code == CXX) cxx_remove(r);
            before.pc = dest->pc;
            before.x[0] = dest->value;
            *origin = before;
            RtlRestoreContext(origin, r);
        }
    }
    return 0;
}

static NORETURN void transfer(Record *r, Context *origin, Destination dest) {
    if (dest.frame && !wxe_executable(dest.pc)) terminate(0xc0000029);
    r->flags |= UNWINDING | (dest.frame ? 0 : EXIT_UNWIND);
    walk(r, origin, &dest);
    unhandled(r, origin);
}

EXPORT NORETURN void RtlUnwindEx(U64 frame, U64 target, Record *r, U64 value,
                                 Context *ctx, void *history) {
    if (!ctx) terminate(0xc000000d);
    RtlCaptureContext(ctx);
    Frame self;
    if (!wxe_step(ctx->pc, ctx, &self, 0)) terminate(0xc0000028);
    Record synthetic = {.code = 0xc0000027, .address = (void *)ctx->pc};
    transfer(r ? r : &synthetic, ctx, (Destination){frame, target, value, history, 0});
}

EXPORT NORETURN void KiUserExceptionDispatcher(Record *r, Context *ctx) {
    if (!ctx || !r || r->count > 15) terminate(0xc000000d);
    CxxLevel level;
    if (r->code == CXX) cxx_push(&level, r, ctx);
    ExceptionPointers info = {r, ctx};
    if (notify(&handlers, r, ctx) || walk(r, ctx, 0) || WxeUnhandledExceptionFilter(&info) < 0) {
        if (r->flags & NONCONTINUABLE) terminate(0xc0000025);
        notify(&continuations, r, ctx);
        if (r->code == CXX) cxx_remove(r);
        RtlRestoreContext(ctx, r);
    }
    if (r->code == CXX) cxx_terminate();
    unhandled(r, ctx);
}
