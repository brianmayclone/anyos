// SPDX-License-Identifier: MIT
// Win64 user-space software exception dispatch. No signal translation or
// kernel context switching is needed for RaiseException or an MSVC throw.
#include <stdint.h>
#include <stddef.h>

#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
typedef uint32_t U32;
typedef uint64_t U64;
typedef uint8_t Byte;
typedef struct __declspec(align(16)) {
    U64 home[6];
    U32 flags, mxcsr;
    uint16_t segments[6];
    U32 eflags;
    U64 debug[6], reg[16], rip;
    Byte fx[512], extended[464];
} Context;
_Static_assert(sizeof(Context) == 1232 && offsetof(Context, reg) == 120 &&
               offsetof(Context, fx) == 256, "AMD64 CONTEXT");

typedef struct Record Record;
struct Record {
    U32 code, flags;
    Record *nested;
    void *address;
    U32 count, pad;
    U64 params[15];
};
typedef struct {
    Record *record;
    Context *context;
} Pointers;
typedef int (*Filter)(Pointers *);
enum { NONCONTINUABLE = 1, CXX = 0xe06d7363u, BAD_RESUME = 0xc0000025u };

IMPORT int GetModuleHandleExA(U32, const void *, void **);
IMPORT void *GetStdHandle(U32);
IMPORT int WriteFile(void *, const void *, U32, U32 *, void *);
IMPORT __declspec(noreturn) void ExitProcess(U32);

EXPORT void *RtlPcToFileHeader(const void *pc, void **base) {
    void *image = NULL;
    if (pc)
        GetModuleHandleExA(6, pc, &image); // FROM_ADDRESS | UNCHANGED_REFCOUNT
    if (base)
        *base = image;
    return image;
}

static Filter top_filter;

EXPORT Filter SetUnhandledExceptionFilter(Filter next) {
    return __atomic_exchange_n(&top_filter, next, __ATOMIC_ACQ_REL);
}

EXPORT int UnhandledExceptionFilter(Pointers *info) {
    Filter filter = __atomic_load_n(&top_filter, __ATOMIC_ACQUIRE);
    return filter && info && info->record && info->context ? filter(info) : 0;
}

static __declspec(noreturn) void fatal(U32 status) {
    char text[] = "WXE64: unhandled exception 0x00000000\n";
    for (unsigned i = 0; i < 8; ++i)
        text[sizeof(text) - 3 - i] = "0123456789abcdef"[(status >> (i * 4)) & 15];
    U32 written;
    WriteFile(GetStdHandle((U32)-12), text, sizeof(text) - 1, &written, NULL);
    ExitProcess(status);
}

static void clear(void *ptr, size_t size) {
    Byte *bytes = ptr;
    for (size_t i = 0; i < size; ++i)
        bytes[i] = 0;
}

#include "unwind64.h"

IMPORT U32 FlsAlloc(void (*)(void *));
IMPORT int FlsFree(U32);
IMPORT int FlsSetValue(U32, void *);
IMPORT void *FlsGetValue(U32);
IMPORT void *GetProcessHeap(void);
IMPORT void *HeapAlloc(void *, U32, size_t);
IMPORT int HeapFree(void *, U32, void *);

typedef struct Dispatch Dispatch;
typedef struct {
    Record *record;
    Context *context;
    int processing;
    unsigned depth;
    Dispatch *active;
    void (*terminate)(void);
    struct CatchTransfer *rethrow;
} ThreadState;
static U32 slot = UINT32_MAX;
static void release_state(void *value) { HeapFree(GetProcessHeap(), 0, value); }

static ThreadState *thread_state(void) {
    U32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    if (index == UINT32_MAX) {
        U32 candidate = FlsAlloc(release_state);
        if (candidate == UINT32_MAX)
            fatal(0xc0000017u);
        if (__atomic_compare_exchange_n(&slot, &index, candidate, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE))
            index = candidate;
        else
            FlsFree(candidate);
    }
    ThreadState *state = FlsGetValue(index);
    if (!state) {
        state = HeapAlloc(GetProcessHeap(), 8, sizeof(*state));
        if (!state || !FlsSetValue(index, state))
            fatal(0xc0000017u);
    }
    return state;
}

EXPORT Record **__current_exception(void) { return &thread_state()->record; }
EXPORT Context **__current_exception_context(void) { return &thread_state()->context; }
EXPORT int *__processing_throw(void) { return &thread_state()->processing; }
EXPORT int __uncaught_exceptions(void) { return thread_state()->processing; }
EXPORT int __uncaught_exception(void) { return thread_state()->processing != 0; }

typedef void (*Terminate)(void);

EXPORT Terminate set_terminate(Terminate next) {
    ThreadState *state = thread_state();
    Terminate old = state->terminate;
    state->terminate = next;
    return old;
}
EXPORT Terminate _get_terminate(void) { return thread_state()->terminate; }

EXPORT __declspec(noreturn) void terminate(void) {
    ThreadState *state = thread_state();
    U32 code = state->record ? state->record->code : 0x40000015u;
    Terminate handler = set_terminate(NULL);
    if (handler)
        handler();
    fatal(code);
}

EXPORT __declspec(noreturn) void __std_terminate(void) { terminate(); }

// AMD64 DISPATCHER_CONTEXT prefix followed by dispatch-local bookkeeping.
// No frames are unwound until a filter or typed catch accepts the record.
typedef struct {
    Context saved;
    Image image;
    Function *function;
    Landing land;
    int catching, stop_state, can_rethrow;
    void *catch_dest;
    U32 catch_size;
} Frame;
struct Dispatch {
    U64 control_pc, image_base;
    Function *entry;
    U64 establisher, target;
    Context *context;
    void *handler, *data, *history;
    U32 scope, padding;
    Frame *frame;
    U64 accepted;
    int invalid;
};

#include "cxxframe.h"

typedef int (*Routine)(Record *, U64, Context *, Dispatch *);
typedef struct {
    U32 start, end, handler, target;
} Scope;

EXPORT int __C_specific_handler(Record *record, U64 establisher, Context *ctx, Dispatch *d) {
    if (!d || d != thread_state()->active)
        return 1; // ExceptionContinueSearch
    const Image *img = &d->frame->image;
    U64 pos = d->control_pc - d->image_base;
    U64 off = (U64)d->data - d->image_base;
    const Byte *table = span(img, off, 4);
    U32 count = table ? read32(table) : UINT32_MAX;
    const Scope *scope = span(img, off + 4, (U64)count * sizeof(Scope));
    if (count > 4096 || (count && !scope)) {
        d->invalid = 1;
        return 1;
    }
    for (U32 i = d->scope; i < count; ++i) {
        const Scope *s = &scope[i];
        if (pos < s->start || pos >= s->end)
            continue;
        void *callback = span(img, s->handler, 1);
        if (!s->handler || !callback || s->end > img->size) {
            d->invalid = 1;
            return 1;
        }
        d->scope = i + 1;
        if (record->flags & 2) {
            U64 target = d->target - d->image_base;
            if (s->target || (target >= s->start && target < s->end))
                continue;
            ((void (*)(int, U64))callback)(1, establisher);
        } else if (s->target) {
            Pointers info = {record, ctx};
            int result = s->handler == 1 ? 1 : ((int (*)(Pointers *, U64))callback)(&info, establisher);
            if (result < 0)
                return 0; // ExceptionContinueExecution
            if (result > 0) {
                d->accepted = (U64)span(img, s->target, 1);
                if (!d->accepted)
                    d->invalid = 1;
                return 1;
            }
        }
    }
    return 1;
}

// Clang's AMD64 linker writes the RVA of an import thunk into .xdata.
// Only invoke language handlers supported by this dispatcher. An unknown
// handler must not silently let an outer catch bypass an intervening frame.
static Routine language_handler(Frame *frame) {
    const Image *img = &frame->image;
    U64 offset = (U64)frame->land.handler - (U64)img->base;
    Byte *code = span(img, offset, 6);
    if (!code || code[0] != 0xff || code[1] != 0x25)
        return NULL;
    U64 target = offset + 6 + (int32_t)read32(code + 2);
    void *slot = span(img, target, 8);
    Routine handler = NULL;
    if (slot)
        duplicate(&handler, slot, 8);
    if (handler == __C_specific_handler || handler == __CxxFrameHandler3)
        return handler;
    return NULL;
}

static int invoke(ThreadState *thread, Frame *f, Pointers *info, U64 target, U64 *accepted) {
    Routine handler = language_handler(f);
    if (!handler)
        return -1;
    Dispatch d;
    clear(&d, sizeof(d));
    d.control_pc = f->saved.rip;
    d.image_base = (U64)f->image.base;
    d.entry = f->function;
    d.establisher = f->land.frame;
    d.target = target;
    d.context = &f->saved;
    d.handler = f->land.handler;
    d.data = f->land.data;
    d.frame = f;
    Dispatch *old = thread->active;
    thread->active = &d;
    int result = handler(info->record, d.establisher, info->context, &d);
    thread->active = old;
    if (accepted)
        *accepted = d.accepted;
    return d.invalid ? -1 : result;
}

enum { FRAME_LIMIT = 128 };
static int dispatch_frames(ThreadState *thread, Pointers *info, Frame *frames) {
    Context cursor;
    unsigned first = 0;
    duplicate(&cursor, info->context, sizeof(cursor));
    for (unsigned i = 0; i < FRAME_LIMIT; ++i) {
        Frame *f = &frames[i];
        f->catching = 0;
        f->catch_dest = NULL;
        duplicate(&f->saved, &cursor, sizeof(cursor));
        if (!image_at(cursor.rip, &f->image))
            return 0;
        f->function = lookup(&f->image, cursor.rip);
        if (!unwind(&f->image, cursor.rip, f->function, &cursor, &f->land, NULL) ||
            cursor.reg[4] <= f->saved.reg[4])
            return 0;
        if (!(f->land.flags & 1))
            continue;
        U64 target = 0;
        int result = invoke(thread, f, info, 0, &target);
        if (result < 0)
            return 0;
        if (result == 0)
            return 1; // continue at the exception context
        if (!target)
            continue;
        U32 flags = info->record->flags;
        info->record->flags |= 2; // EXCEPTION_UNWINDING
        for (unsigned j = first; j <= i; ++j) {
            Frame *cleanup = &frames[j];
            if (j == i)
                info->record->flags |= 0x20; // EXCEPTION_TARGET_UNWIND
            if ((cleanup->land.flags & 2) && invoke(thread, cleanup, info, target, NULL) < 0)
                fatal(info->record->code);
        }
        info->record->flags = flags;
        if (f->catching) {
            target = run_catch(thread, f, info->record, target);
            if (!target) {
                // A direct rethrow keeps the same exception object. The
                // frames already cleaned up must never run their actions twice.
                first = i + 1;
                continue;
            }
        }
        duplicate(info->context, &f->saved, sizeof(*info->context));
        info->context->rip = target;
        info->context->reg[4] = f->land.frame;
        info->context->reg[0] = info->record->code;
        return 2; // nonlocal transfer to an accepted handler
    }
    return 0;
}

static void make_record(Record *record, Context *ctx, int kind) {
    clear(record, sizeof(*record));
    record->address = (void *)ctx->rip;
    if (kind == 1) {
        record->code = CXX;
        record->flags = NONCONTINUABLE;
        record->count = 4;
        record->params[0] = 0x19930520;
        record->params[1] = ctx->reg[1];
        record->params[2] = ctx->reg[2];
        record->params[3] = (U64)RtlPcToFileHeader((void *)ctx->reg[2], NULL);
    } else {
        record->code = (U32)ctx->reg[1];
        record->flags = (U32)ctx->reg[2] & NONCONTINUABLE;
        const U64 *args = (const U64 *)ctx->reg[9];
        if (args) {
            U32 count = (U32)ctx->reg[8];
            record->count = count > 15 ? 15 : count;
            for (U32 i = 0; i < record->count; ++i)
                record->params[i] = args[i];
        }
    }
}

void wxe_dispatch_exception(Context *ctx, int kind) {
    if (kind == 1 && !ctx->reg[1] && !ctx->reg[2]) {
        resume_search(ctx);
        return;
    }
    Record local;
    Record *record = &local;
    if (kind == 2) {
        record = (Record *)ctx->reg[1];
        if (!record || record->count > 15)
            fatal(0xc000000du);
        record->address = (void *)ctx->rip;
    } else {
        make_record(record, ctx, kind);
    }
    Pointers info = {record, ctx};
    U32 status = record->code, flags = record->flags;
    ThreadState *thread = thread_state();
    Record *old = thread->record;
    Context *previous = thread->context;
    if (++thread->depth > 8)
        fatal(status);
    thread->record = record;
    thread->context = ctx;
    if (status == CXX)
        ++thread->processing;
    Frame *frames = HeapAlloc(GetProcessHeap(), 0, FRAME_LIMIT * sizeof(Frame));
    if (!frames)
        fatal(0xc0000017u);
    int resume = dispatch_frames(thread, &info, frames);
    HeapFree(GetProcessHeap(), 0, frames);
    if (!resume)
        resume = UnhandledExceptionFilter(&info) == -1;
    if (status == CXX)
        --thread->processing;
    thread->record = old;
    thread->context = previous;
    --thread->depth;
    if (resume) {
        if (resume == 2 || !(flags & NONCONTINUABLE))
            return;
        fatal(BAD_RESUME);
    }
    fatal(status);
}
