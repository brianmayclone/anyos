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

#define WIN(name, bytes) EXPORT
#include "win32/vectored.h"
#undef WIN

static Filter top_filter;

EXPORT Filter SetUnhandledExceptionFilter(Filter next) {
    return __atomic_exchange_n(&top_filter, next, __ATOMIC_ACQ_REL);
}

#include "win32/resource_write.h"
EXPORT int UnhandledExceptionFilter(Pointers *info) {
    const Record *r = info ? info->record : NULL;
    if (r && r->count >= 2 && wxe_make_resource_writable(r->code, r->params[0], r->params[1])) return -1;
    Filter filter = __atomic_load_n(&top_filter, __ATOMIC_ACQUIRE);
    return filter && info && info->record && info->context ? filter(info) : 0;
}

static void clear(void *ptr, size_t size) {
    Byte *bytes = ptr;
    for (size_t i = 0; i < size; ++i)
        bytes[i] = 0;
}

#include "unwind64.h"

// Accept only complete import names inside the requesting image. Avoid
// printing paths, arbitrary exception arguments or unterminated strings.
enum { NAME_LIMIT = 100 };
static U32 import_name(const Image *img, U64 at, char *out) {
    U64 off = at - (U64)img->base;
    if (off >= img->size)
        return 0;
    for (U32 i = 0; i <= NAME_LIMIT; ++i) {
        const Byte *p = span(img, off + i, 1);
        if (!p)
            return 0;
        Byte c = *p;
        if (!c)
            return i;
        if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
              (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-' ||
              c == '?' || c == '@' || c == '$') || i == NAME_LIMIT)
            return 0;
        out[i] = c;
    }
    return 0;
}

static U32 delay_import(U32 status, const Record *record, char *out) {
    // The MSVC delay helper passes a pointer to a stack-local DelayLoadInfo.
    U64 info[9];
    if ((status != 0xc06d007e && status != 0xc06d007f) || !record ||
        record->count != 1 || !in_stack(user_stack(), record->params[0], sizeof info))
        return 0;
    duplicate(info, (const void *)record->params[0], sizeof info);
    Image img;
    if ((U32)info[0] != sizeof info || !image_at(info[3], &img))
        return 0;
    U32 n = import_name(&img, info[3], out);
    if (!n || status == 0xc06d007e)
        return n;
    out[n++] = '!';
    if ((U32)info[4]) {
        U32 len = import_name(&img, info[5], out + n);
        return len ? n + len : 0;
    }
    U32 ordinal = (U32)info[5];
    if (ordinal > 65535)
        return 0;
    out[n++] = '#';
    U32 first = n;
    for (U32 d = 10000; d; d /= 10)
        if (n != first || ordinal >= d || d == 1)
            out[n++] = '0' + (ordinal / d) % 10;
    return n;
}

static U32 thrown_name(const Record *record, char *out);

static __declspec(noreturn) void fatal_record(U32 status, const Record *record, const char *stage) {
    static const char prefix[] = "WXE64: unhandled exception 0x";
    static const char delay[] = " delay import ";
    char text[sizeof prefix + 8 + sizeof delay + 2 * NAME_LIMIT + 40];
    U32 n = sizeof prefix - 1;
    duplicate(text, prefix, n);
    for (unsigned i = 0; i < 8; ++i)
        text[n++] = "0123456789abcdef"[(status >> (28 - i * 4)) & 15];
    if (stage && (status == CXX || status == 0x21474343u)) {
        const char *tag = status == CXX ? " C++ stage " : " GCC stage ";
        while (*tag) text[n++] = *tag++;
        for (unsigned i = 0; i < 24 && stage[i]; ++i)
            text[n++] = stage[i];
    }
    U32 len = delay_import(status, record, text + n + sizeof delay - 1);
    if (len) {
        duplicate(text + n, delay, sizeof delay - 1);
        n += sizeof delay - 1 + len;
    } else if (status == CXX && record) {
        static const char type[] = " C++ type ";
        len = thrown_name(record, text + n + sizeof type - 1);
        if (len) {
            duplicate(text + n, type, sizeof type - 1);
            n += sizeof type - 1 + len;
        }
    }
    text[n++] = '\n';
    U32 written;
    WriteFile(GetStdHandle((U32)-12), text, n, &written, NULL);
    ExitProcess(status);
}

static __declspec(noreturn) void fatal(U32 status) {
    fatal_record(status, NULL, NULL);
}

IMPORT U32 FlsAlloc(void (*)(void *));
IMPORT int FlsFree(U32);
IMPORT int FlsSetValue(U32, void *);
IMPORT void *FlsGetValue(U32);
IMPORT void *GetProcessHeap(void);
IMPORT void *HeapAlloc(void *, U32, size_t);
IMPORT int HeapFree(void *, U32, void *);
IMPORT U32 GetLastError(void);
IMPORT void SetLastError(U32);

typedef struct Dispatch Dispatch;
typedef struct GnuContinuation GnuContinuation;
// One running exception dispatch. A handler may leave it for good, through
// RtlRestoreContext or its own code, without returning here. What has to be
// undone then must not live on the abandoned stack.
enum { LEVELS = 32 };
#define LIVE 0x5758452d4c495645ull
typedef struct {
    U64 at; // address of a mark in the dispatcher's own stack frame
    Record *record;
    Context *context;
    Dispatch *active;
    void *frames;
    int throwing;
} Level;
static void release_continuations(GnuContinuation *);
typedef struct {
    // VCRUNTIME140_1 retrieves the x64 CRT thread-data block through
    // __current_exception and __processing_throw. Its adjacent fields
    // must not overlap the dispatcher's private state.
    U32 nlg;
    void *unexpected, *translator, *purecall;
    Record *record;
    Context *context;
    int processing;
    void *exception_spec;
    int rethrowing;
    void *exit_context, *unwind_context, *frame_info;
    U64 image_base, throw_image_base;
    void *foreign_exception;

    unsigned depth;
    Dispatch *active;
    void (*terminate)(void);
    GnuContinuation *pending;
    Level levels[LEVELS];
} ThreadState;
_Static_assert(offsetof(ThreadState, record) == 0x20 && offsetof(ThreadState, context) == 0x28 &&
               offsetof(ThreadState, processing) == 0x30 && offsetof(ThreadState, exception_spec) == 0x38 &&
               offsetof(ThreadState, depth) == 0x78, "x64 VCRUNTIME thread data");
static U32 slot = UINT32_MAX;
static void release_state(void *value) {
    if (value) {
        ThreadState *state = value;
        release_continuations(state->pending);
        while (state->depth)
            if (state->levels[--state->depth].frames)
                HeapFree(GetProcessHeap(), 0, state->levels[state->depth].frames);
        HeapFree(GetProcessHeap(), 0, value);
    }
}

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
    fatal_record(code, state->record, "terminate");
}

EXPORT __declspec(noreturn) void __std_terminate(void) { terminate(); }

// C++/CLI code runs destructors under this filter while it unwinds. A C++
// exception that leaves a destructor there ends the program. Managed and
// system exceptions go on to the next frame.
EXPORT int __FrameUnwindFilter(Record **pointers) {
    if (pointers && *pointers && (*pointers)->code == CXX) terminate();
    return 0; // EXCEPTION_CONTINUE_SEARCH
}

// AMD64 DISPATCHER_CONTEXT prefix followed by dispatch-local bookkeeping.
// No frames are unwound until a filter or typed catch accepts the record.
typedef struct Frame {
    Context saved;
    Image image;
    Function *function;
    const Context *caller; // valid only while the search asks this frame
    Landing land;
    int catching, stop_state;
    U32 scope; // first scope a collided unwind still has to visit
    void *routine; // handler named by a collided unwind, in any image
    Dispatch *left; // the running catch block that the exception came out of
    U64 root;       // frame of the function that a catch block belongs to
    const struct TryBlock *catch_block;
    const struct Catchable *catch_type;
    void *catch_dest, *catch_copy;
    int catch_reference;
    void (*destroy)(void *);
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
    Frame *first;
    Pointers *original;
    Context *resume;
    volatile int transferred;
    U64 callback_sp;
    Dispatch *parent, *propagate;
    Frame *unwinding;
    U64 destination;
    U64 live;
    // While a catch block runs: its try block and the exception object.
    const struct TryBlock *catch_block;
    void *object;
    void (*destroy)(void *);
};

static void enter_level(ThreadState *t, volatile U64 *mark, void *frames, int throwing) {
    if (t->depth == LEVELS)
        fatal_record(t->record ? t->record->code : 0xc00000fdu, t->record, "recursion");
    *mark = (U64)mark ^ LIVE;
    t->levels[t->depth++] = (Level){(U64)mark, t->record, t->context, t->active, frames, throwing};
    if (throwing)
        ++t->processing;
}
static void leave_level(ThreadState *t) {
    Level *l = &t->levels[--t->depth];
    if (l->throwing)
        --t->processing;
    t->record = l->record;
    t->context = l->context;
    t->active = l->active;
    if (l->frames)
        HeapFree(GetProcessHeap(), 0, l->frames);
}
// Forget the dispatches that code running at this stack pointer has left
// behind. Those below it are gone. Deeper calls may since have reused the
// stack of others, which then lost their mark.
static void prune(ThreadState *t, U64 sp) {
    Stack stack = user_stack();
    while (t->depth) {
        U64 at = t->levels[t->depth - 1].at;
        if (!in_stack(stack, at, 8) || (at >= sp && *(volatile U64 *)at == (at ^ LIVE)))
            break; // alive, or on the stack of another fiber
        leave_level(t);
    }
    Dispatch *base = t->depth ? t->levels[t->depth - 1].active : NULL;
    while (t->active && t->active != base && in_stack(stack, (U64)t->active, sizeof(Dispatch))) {
        int intact = t->active->live == ((U64)t->active ^ LIVE);
        if (intact && (U64)t->active >= sp)
            break;
        t->active = intact ? t->active->parent : base;
    }
}
void wxe_abandon_dispatch(U64 sp) {
    U32 index = __atomic_load_n(&slot, __ATOMIC_ACQUIRE);
    U32 error = GetLastError();
    ThreadState *state = index == UINT32_MAX ? NULL : FlsGetValue(index);
    if (state)
        prune(state, sp);
    SetLastError(error);
}

static int executable(const Image *img, U64 pc);
#include "cxxframe.h"

// Walk the same PE unwind metadata as exception dispatch, without running
// handlers or changing the caller's context. Capture starts in this routine,
// so the first unwind reaches the first observable return address.
EXPORT uint16_t RtlCaptureStackBackTrace(U32 skip, U32 count, void **frames, U32 *hash) {
    U32 sum = 0, used = 0;
    if (frames && count) {
        Context cursor;
        RtlCaptureContext(&cursor);
        while (used < count && used < UINT16_MAX && cursor.rip) {
            U64 previous = cursor.reg[4];
            // The context points *after* a call, possibly at an epilogue.
            U64 pc = cursor.rip - 1;
            Image img;
            Landing land;
            if (!unwind_image(pc, &img) ||
                !unwind(&img, pc, lookup(&img, pc), &cursor, &land, NULL) ||
                cursor.reg[4] <= previous || !cursor.rip)
                break;
            if (skip) {
                --skip;
                continue;
            }
            frames[used++] = (void *)cursor.rip;
            if (hash) sum += (U32)cursor.rip;
        }
    }
    if (hash) *hash = sum;
    return (uint16_t)used;
}
#include "rtti64.h"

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

// The handler can be an import thunk, a compiler's local security-cookie
// wrapper, or another language's routine in the application's PE image.
static int executable(const Image *img, U64 pc) {
    U64 rva = pc - (U64)img->base;
    if (!span(img, rva, 1))
        return 0;
    if (img->dynamic) return dynamic_access(pc, 1, 1);
    U32 nt = read32(img->base + 60);
    U32 count = read32(img->base + nt + 4) >> 16;
    U32 opt = read32(img->base + nt + 20) & 0xffffu;
    const Byte *sections = span(img, nt + 24 + opt, (U64)count * 40);
    if (!sections || count > 96)
        return 0;
    for (U32 i = 0; i < count; ++i) {
        const Byte *s = sections + i * 40;
        if (rva - read32(s + 12) < read32(s + 8))
            return (read32(s + 36) & 0x20000000u) != 0;
    }
    return 0;
}

static Routine language_handler(Frame *frame) {
    const Image *img = &frame->image;
    if (frame->routine) {
        Image owner;
        return image_at((U64)frame->routine, &owner) && executable(&owner, (U64)frame->routine)
                   ? (Routine)frame->routine : NULL;
    }
    U64 offset = (U64)frame->land.handler - (U64)img->base;
    Byte *code = span(img, offset, 6);
    if (!code || !executable(img, (U64)code))
        return NULL;
    if (code[0] != 0xff || code[1] != 0x25)
        return (Routine)code;
    U64 target = offset + 6 + (int32_t)read32(code + 2);
    void *slot = span(img, target, 8);
    Routine handler = NULL;
    if (slot)
        duplicate(&handler, slot, 8);
    Image dll;
    if (handler && image_at((U64)handler, &dll) && executable(&dll, (U64)handler))
        return handler;
    return NULL;
}

enum { COLLIDED = 3, TRANSFERRED = 4 };
static __declspec(noinline) int call_handler(Routine handler, Dispatch *d, Pointers *info) {
    Context resume;
    if (d->first) {
        d->resume = &resume;
        RtlCaptureContext(&resume);
        if (d->transferred)
            return TRANSFERRED;
    }
    int result = handler(info->record, d->establisher, info->context, d);
    // Other dispositions must not be mistaken for successful handling or a
    // completed transfer.
    return result == 0 || result == 1 || result == COLLIDED ? result : -1;
}

static int invoke(ThreadState *thread, Frame *f, Pointers *info, U64 target,
                  U64 *accepted, Frame *first, Dispatch **crossed) {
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
    // The search has already unwound this frame when it asks the handler,
    // which so gets the registers of the caller. The second pass unwinds the
    // frame afterwards and passes the registers of the frame itself.
    d.context = accepted && f->caller ? (Context *)f->caller : &f->saved;
    d.handler = f->land.handler;
    d.data = f->land.data;
    d.frame = f;
    d.first = first;
    d.original = info;
    d.scope = f->scope;
    d.live = (U64)&d ^ LIVE;
    Dispatch *old = thread->active;
    d.parent = old;
    thread->active = &d;
    int result = call_handler(handler, &d, info);
    d.live = 0;
    thread->active = old;
    if (result == TRANSFERRED && crossed && d.propagate)
        *crossed = d.propagate;
    if (result == COLLIDED) {
        // The handler has replaced the frame: go on with its registers.
        if (!d.context || !d.handler) return -1;
        duplicate(&f->saved, d.context, sizeof f->saved);
        f->saved.rip = d.control_pc;
        f->routine = d.handler;
        f->scope = d.scope;
    }
    if (accepted)
        *accepted = d.accepted;
    return d.invalid ? -1 : result;
}

// Unwind the frame that a handler has put in place of its own.
static int adopt_frame(Frame *f, Context *cursor) {
    duplicate(cursor, &f->saved, sizeof *cursor);
    if (!unwind_image(cursor->rip, &f->image)) return 0;
    f->function = lookup(&f->image, cursor->rip);
    void *routine = f->routine;
    if (!unwind(&f->image, cursor->rip, f->function, cursor, &f->land, NULL) ||
        cursor->reg[4] <= f->saved.reg[4])
        return 0;
    if (f->land.handler == routine) f->routine = NULL;
    else f->land.handler = routine;
    f->land.flags |= 3;
    return 1;
}

// The buffer belongs to the caller of RtlUnwindEx. Windows leaves everything
// behind the floating point state alone, and Free Pascal reserves less than a
// whole CONTEXT for it.
static void hand_over(Context *buffer, const Context *from) {
    duplicate(buffer, from, offsetof(Context, extended));
}

static void unwind_frames(ThreadState *thread, Frame *first, Frame *last, Pointers *info, U64 target, int has_target) {
    // A handler sees the registers of its own frame. The caller of
    // RtlUnwindEx may pass one of these very frames as its buffer.
    int separate = (U64)info->context - (U64)first >= (U64)(last + 1) - (U64)first;
    U32 flags = info->record->flags;
    info->record->flags |= 2; // EXCEPTION_UNWINDING
    Dispatch *pass = thread->active;
    for (Frame *f = first; f <= last; ++f) {
        if (pass && pass->frame == last && has_target)
            pass->unwinding = f;
        if (f == last && has_target)
            info->record->flags |= 0x20; // EXCEPTION_TARGET_UNWIND
        if (separate && has_target == 2)
            hand_over(info->context, &f->saved);
        leave_catch(f, info->record);
        if ((f->land.flags & 2) && invoke(thread, f, info, target, NULL, NULL, NULL) != 1)
            fatal_record(info->record->code, info->record, "cleanup");
    }
    if (pass && pass->frame == last && has_target)
        pass->unwinding = NULL;
    info->record->flags = flags;
}

__declspec(noreturn) void wxe_resume_dispatch(Context *);
void wxe_consolidate_return(void);

static __declspec(noreturn) void transfer(Dispatch *d, const Context *ctx) {
    duplicate(d->original->context, ctx, sizeof *ctx);
    d->transferred = 1;
    wxe_resume_dispatch(d->resume);
}

enum { FRAME_LIMIT = 128, GNU_THROW = 0x20474343u, GNU_CLEANUP = 0x21474343u };

// MinGW SEH executes destructors in the original function, then resumes
// phase two via RtlUnwindEx. Preserve only still-unvisited, already checked
// frames. No walk through the suspended dispatcher or arbitrary new target.
struct GnuContinuation {
    GnuContinuation *prev;
    U64 object, target;
    Dispatch *parent;
    unsigned count;
    Frame frames[];
};
static void release_continuations(GnuContinuation *p) {
    while (p) {
        GnuContinuation *next = p->prev;
        HeapFree(GetProcessHeap(), 0, p);
        p = next;
    }
}

static Dispatch *gnu_collision(ThreadState *thread, Pointers *info) {
    Dispatch *cleanup = thread->active;
    Record *r = info->record;
    if (r->code != GNU_CLEANUP || r->count != 4 || !cleanup || !cleanup->parent)
        return NULL;
    Dispatch *outer = cleanup->parent;
    Record *original = cleanup->original->record;
    Frame *f = cleanup->frame;
    if (f != outer->unwinding || f == outer->frame ||
        original->code != GNU_THROW || original->count != 4 ||
        !(original->flags & 2) || (original->flags & 0x20) ||
        r->params[0] != original->params[0] || r->params[1] != f->land.frame ||
        r->params[2] != original->params[2] || r->params[3] != original->params[3] ||
        !executable(&f->image, r->params[2]))
        return NULL;
    // Let the same language handler validate and install the cleanup
    // context, including RDX in its EXCEPTION_TARGET_UNWIND pass.
    if (invoke(thread, f, info, 0, NULL, f, NULL) != TRANSFERRED)
        return NULL;
    unsigned depth = 1;
    for (GnuContinuation *cur = thread->pending; cur; cur = cur->prev)
        if (++depth > 8) fatal_record(GNU_CLEANUP, r, "recursion");
    unsigned count = outer->frame - f;
    size_t size = count * sizeof(*f);
    GnuContinuation *p = HeapAlloc(GetProcessHeap(), 0, sizeof(*p) + size);
    if (!p) fatal(0xc0000017u);
    p->object = r->params[0];
    p->parent = outer->parent;
    p->target = outer->destination;
    p->count = count;
    duplicate(p->frames, f + 1, size);
    p->prev = thread->pending;
    thread->pending = p;
    return outer;
}

EXPORT __declspec(noreturn) void RtlUnwindEx(U64, U64, Record *, U64, Context *, void *);
static __declspec(noreturn) void resume_gnu(ThreadState *thread, GnuContinuation *p,
                                             Record *record, Context *ctx) {
    Context resume;
    Pointers info = {record, ctx};
    Dispatch d;
    clear(&d, sizeof d);
    d.original = &info;
    d.resume = &resume;
    d.first = p->frames;
    d.frame = p->frames + p->count - 1;
    d.parent = thread->active;
    d.live = (U64)&d ^ LIVE;
    thread->pending = p->prev;
    thread->active = &d;
    RtlCaptureContext(&resume);
    if (!d.transferred)
        RtlUnwindEx(d.frame->land.frame, p->target, record, p->object, ctx, NULL);
    thread->active = d.parent;
    HeapFree(GetProcessHeap(), 0, p);
    wxe_resume_dispatch(ctx);
}

static void copy_record(Record *local, Record **record, U64 address) {
    if (*record) return;
    clear(local, sizeof *local);
    local->code = 0xc0000027u; // STATUS_UNWIND
    local->address = (void *)address;
    *record = local;
}

// Unwind from the caller to any frame of this thread. Where a dispatcher
// lies in between, the stack logically continues with the code it was
// started for.
static __declspec(noreturn) void unwind_stack(ThreadState *thread, Context *cursor, U64 frame, U64 target,
                                              Record *record, U64 value, Context *ctx) {
    enum { BAD_TARGET = 0xc0000029u, BAD_STACK = 0xc0000028u, CONSOLIDATE = 0x80000029u };
    Record local;
    copy_record(&local, &record, cursor->rip);
    Pointers info = {record, ctx};
    Dispatch *outer = thread->active;
    Frame *f = HeapAlloc(GetProcessHeap(), 8, sizeof *f);
    if (!f) fatal(0xc0000017u);
    volatile U64 mark;
    enter_level(thread, &mark, f, 0);
    U32 scope = 0;
    Dispatch *left = NULL;
    for (;;) {
        if (outer && in_stack(user_stack(), (U64)outer, sizeof *outer) && cursor->reg[4] > (U64)outer) {
            Dispatch *d = outer;
            if (d->live != ((U64)d ^ LIVE)) fatal(BAD_STACK);
            // A callback stands for the frame it was called for.
            int search = !d->callback_sp && (d->first || d->resume);
            duplicate(cursor, search ? d->original->context : &d->frame->saved, sizeof *cursor);
            left = d->callback_sp ? d : NULL;
            scope = search ? 0 : d->scope;
            outer = d->parent;
            if (cursor->reg[4] <= (U64)d) fatal(BAD_STACK);
            continue;
        }
        clear(f, sizeof *f);
        duplicate(&f->saved, cursor, sizeof *cursor);
        f->scope = scope;
        f->left = left;
        scope = 0;
        left = NULL;
        if (!unwind_image(cursor->rip, &f->image)) fatal(BAD_STACK);
        f->function = lookup(&f->image, cursor->rip);
        if (!unwind(&f->image, cursor->rip, f->function, cursor, &f->land, NULL) ||
            cursor->reg[4] <= f->saved.reg[4])
            fatal(BAD_STACK);
        if (f->land.frame > frame) fatal(BAD_TARGET);
        int last = f->land.frame == frame;
        leave_catch(f, record);
        if (f->land.flags & 2) {
            record->flags |= last ? 0x22 : 2; // EXCEPTION_UNWINDING, EXCEPTION_TARGET_UNWIND
            hand_over(ctx, &f->saved);
            int result = invoke(thread, f, &info, target, NULL, NULL, NULL);
            for (unsigned turn = 0; result == COLLIDED && turn < FRAME_LIMIT; ++turn) {
                if (!adopt_frame(f, cursor) || f->land.frame > frame) fatal(BAD_STACK);
                last = f->land.frame == frame;
                if (last) record->flags |= 0x20;
                hand_over(ctx, &f->saved);
                result = invoke(thread, f, &info, target, NULL, NULL, NULL);
            }
            if (result != 1)
                fatal_record(record->code, record, "cleanup");
        }
        if (last) break;
    }
    hand_over(ctx, &f->saved);
    ctx->reg[4] = frame;
    ctx->reg[0] = value;
    if (record->code == CONSOLIDATE) {
        U64 sp;
        target = wxe_consolidate((U64 (*)(Record *))record->params[0], record, &sp);
    }
    if (!executable(&f->image, target)) fatal(BAD_TARGET);
    ctx->rip = target;
    prune(thread, frame);
    wxe_resume_dispatch(ctx);
}

// A language handler's second pass to its current establisher uses the
// frames the search has already walked and checked. The target address must
// be valid only if the unwind arrives there: a handler may take over in the
// target frame. CoreCLR passes a deliberately bad one.
EXPORT __declspec(noreturn) void RtlUnwindEx(U64 frame, U64 target, Record *record,
                                             U64 value, Context *ctx, void *history) {
    (void)history;
    enum { BAD_TARGET = 0xc0000029u, CONSOLIDATE = 0x80000029u };
    ThreadState *thread = thread_state();
    Context cursor;
    RtlCaptureContext(&cursor);
    prune(thread, cursor.reg[4]);
    Dispatch *d = thread->active;
    GnuContinuation *p = thread->pending;
    if (p && d == p->parent && ctx && record && record->code == GNU_THROW && record->count == 4 &&
        (record->flags & NONCONTINUABLE) && value == p->object && target == p->target &&
        frame == p->frames[p->count - 1].land.frame && record->params[0] == value &&
        record->params[1] == frame && record->params[2] == target)
        resume_gnu(thread, p, record, ctx);
    if (!ctx || !frame || (record && record->count > 15))
        fatal(BAD_TARGET);
    U64 (*consolidate)(Record *) = NULL;
    if (record && record->code == CONSOLIDATE) {
        Image image;
        if (!record->count || !image_at(record->params[0], &image) ||
            !executable(&image, record->params[0]))
            fatal(BAD_TARGET);
        consolidate = (U64 (*)(Record *))record->params[0];
    }
    if (!d || !d->first || !d->resume || d->frame->land.frame != frame)
        unwind_stack(thread, &cursor, frame, target, record, value, ctx);
    Record local;
    copy_record(&local, &record, d->control_pc);
    Pointers info = {record, ctx};
    Frame *first = d->first;
    d->first = NULL;
    d->destination = target;
    unwind_frames(thread, first, d->frame, &info, target, 2);
    hand_over(ctx, &d->frame->saved);
    ctx->reg[4] = frame;
    ctx->reg[0] = value;
    // STATUS_UNWIND_CONSOLIDATE keeps the throwing stack available to
    // the C++ runtime. It invokes the catch funclet and returns its IP.
    if (consolidate) {
        target = wxe_consolidate(consolidate, record, &d->callback_sp);
        d->callback_sp = 0;
    }
    if (!executable(&d->frame->image, target))
        fatal(BAD_TARGET);
    ctx->rip = target;
    transfer(d, ctx);
}

static int dispatch_frames(ThreadState *thread, Pointers *info, Frame *frames, Dispatch **crossed,
                           const char **stage, int fault) {
    Context cursor;
    duplicate(&cursor, info->context, sizeof(cursor));
    int top = 1;
    for (unsigned i = 0; i < FRAME_LIMIT; ++i, top = 0) {
        Dispatch *left = NULL;
        if (cursor.rip == (U64)wxe_consolidate_return) {
            *stage = "catch";
            // Suspended callbacks further in belong to frames that the walk
            // has already left behind.
            left = *crossed ? (*crossed)->parent : thread->active;
            while (left && left->callback_sp != cursor.reg[4])
                left = left->parent;
            if (!left || left->frame->saved.reg[4] <= cursor.reg[4])
                return 0;
            // Resume the logical stack at the frame whose catch is
            // running. Do not visit its already-unwound inner frames.
            duplicate(&cursor, &left->frame->saved, sizeof cursor);
            *crossed = left;
        }
        Frame *f = &frames[i];
        f->catching = 0;
        f->scope = 0;
        f->routine = NULL;
        f->caller = &cursor;
        f->left = left;
        duplicate(&f->saved, &cursor, sizeof(cursor));
        *stage = "stack-end";
        if (!unwind_image(cursor.rip, &f->image)) {
            // A call through a bad pointer faults at its target. The return
            // address is still on top of the stack.
            if (!fault || !top || !pop64(&cursor, user_stack(), &cursor.rip))
                return 0;
            --i;
            continue;
        }
        *stage = "unwind";
        f->function = lookup(&f->image, cursor.rip);
        if (!unwind(&f->image, cursor.rip, f->function, &cursor, &f->land, NULL) ||
            cursor.reg[4] <= f->saved.reg[4])
            return 0;
        if (!(f->land.flags & 1)) {
            // Only frames with a cleanup matter later. Deep recursion may
            // consist of any number of others.
            if (!(f->land.flags & 2) && !left)
                --i;
            continue;
        }
        U64 target = 0;
        *stage = "handler";
        int result = invoke(thread, f, info, 0, &target, frames, crossed);
        for (unsigned turn = 0; result == COLLIDED; ++turn) {
            if (turn == FRAME_LIMIT || !adopt_frame(f, &cursor)) return 0;
            result = invoke(thread, f, info, 0, &target, frames, crossed);
        }
        f->caller = NULL;
        if (result == TRANSFERRED)
            return 2;
        if (result < 0)
            return 0;
        if (result == 0)
            return 1; // continue at the exception context
        if (!target)
            continue;
        if (f->catching)
            build_catch_object(f, info->record);
        unwind_frames(thread, frames, f, info, target, 1);
        if (f->catching) {
            target = run_catch(thread, f, info, target, crossed);
            if (!target)
                return 2; // the context already leads elsewhere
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
    // Inside RaiseException, not the caller. Runtimes tell from it that no
    // instruction of their own has failed.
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

IMPORT U32 WxeStackGuard(U32 op, U64 value);

#include "win32/debugging64.h"
// A debugger sees a processor breakpoint with the address behind it, handlers
// see the address of the instruction. Returns 1 if the program goes on.
static int ask_debugger(const Pointers *info, int breakpoint, int first_chance) {
    if (!wxe_debugged()) return 0;
    if (breakpoint) ++info->context->rip;
    int done = wxe_debug_exception(info->record, info->context, first_chance);
    if (breakpoint && !done) --info->context->rip;
    return done;
}

enum { ENTRY_FRAME = 1264 + 16 }; // locals, flags and return address

// kind: 0 RaiseException, 1 C++ throw, 2 RtlRaiseException, 3 a processor
// exception whose record the caller has prepared
static void dispatch_exception(Context *ctx, int kind, Record *prepared) {
    // Kinds 0 and 1 describe the frame of the entry routine itself.
    prune(thread_state(), ctx->reg[4] + (kind < 2 ? ENTRY_FRAME : 0));
    int rethrow = kind == 1 && !ctx->reg[1] && !ctx->reg[2];
    int again = 0; // out of one of our own catch blocks
    if (rethrow) {
        ThreadState *state = thread_state();
        const Dispatch *running = state->active;
        while (running && !running->callback_sp)
            running = running->parent;
        again = running && running->catch_block;
        if ((!again && !state->active) || !state->record || state->record->code != CXX)
            fatal_record(CXX, NULL, "orphan-rethrow");
    }
    Record local;
    Record *record = &local;
    if (again) {
        duplicate(record, thread_state()->record, sizeof(*record));
        record->flags = NONCONTINUABLE;
    } else if (kind == 3) {
        record = prepared;
    } else if (kind == 2) {
        record = (Record *)ctx->reg[1];
        if (!record || record->count > 15)
            fatal(0xc000000du);
        record->address = (void *)ctx->rip;
    } else {
        make_record(record, ctx, kind);
    }
    Pointers info = {record, ctx};
    int breakpoint = kind == 3 && record->code == 0x80000003u;
    if (ask_debugger(&info, breakpoint, 1)) return;
    U32 status = record->code, flags = record->flags;
    ThreadState *thread = thread_state();
    Record *old = thread->record;
    Frame *frames = HeapAlloc(GetProcessHeap(), 0, FRAME_LIMIT * sizeof(Frame));
    if (!frames)
        fatal(0xc0000017u);
    volatile U64 mark;
    enter_level(thread, &mark, frames, status == CXX);
    // A native C++ runtime sees an empty rethrow marker in its handler
    // while __current_exception still refers to the original object.
    if (!rethrow) {
        thread->record = record;
        thread->context = ctx;
    }
    Dispatch *crossed = NULL;
    const char *stage = "dispatch";
    int resume = dispatch_vectors(&vectors, &info);
    Dispatch *collision = resume ? NULL : gnu_collision(thread, &info);
    if (collision) resume = 2;
    if (!resume)
        resume = dispatch_frames(thread, &info, frames, &crossed, &stage, kind == 3);
    if (resume == 1) dispatch_vectors(&continue_vectors, &info);
    if (!resume && ask_debugger(&info, breakpoint, 0)) resume = 2;
    if (!resume) {
        int verdict = UnhandledExceptionFilter(&info);
        resume = verdict == -1;
        if (kind == 3 && !resume) {
            if (verdict == 1)
                ExitProcess(status); // the program's own filter has reported it
            // Repeat the instruction. The kernel then reports the crash with
            // the original registers.
            WxeStackGuard(2, ctx->rip);
            resume = 1;
        }
    }
    mark = 0;
    leave_level(thread);
    if (collision) {
        thread->active = collision;
        transfer(collision, ctx);
    }
    if (resume == 2 && crossed) {
        // Return through each suspended dispatcher in turn. Jumping straight
        // to the outermost one would leak its inner frame arrays and leave
        // the thread's current exception and nesting counters inconsistent.
        Dispatch *inner = thread->active;
        if (inner != crossed)
            inner->propagate = crossed;
        transfer(inner, ctx);
    }
    if (resume) {
        if (resume == 2 || !(flags & NONCONTINUABLE))
            return;
        fatal(BAD_RESUME);
    }
    fatal_record(status, rethrow && old ? old : record, stage);
}

void wxe_dispatch_exception(Context *ctx, int kind) {
    dispatch_exception(ctx, kind, NULL);
}

// The saved control and status registers name the floating-point exception.
static U32 float_code(U32 flags) {
    return flags & 1 ? 0xc0000090u   // invalid operation
         : flags & 4 ? 0xc000008eu   // division by zero
         : flags & 2 ? 0xc000008du   // denormal operand
         : flags & 8 ? 0xc0000091u   // overflow
         : flags & 16 ? 0xc0000093u  // underflow
                      : 0xc000008fu; // inexact result
}

// Both a zero divisor and a quotient that does not fit raise the same
// processor exception. Windows tells them apart by looking at the operand.
static int zero_divisor(const Context *ctx) {
    const Byte *p = (const Byte *)ctx->rip;
    U32 rex = 0, word = 0;
    for (int i = 0; i < 4; ++i, ++p) {
        if (*p == 0x66) word = 1;
        else if (*p >= 0x26 && *p <= 0x67 && (*p == 0x26 || *p == 0x2e || *p == 0x36 || *p == 0x3e)) continue;
        else break;
    }
    if ((*p & 0xf0) == 0x40) rex = *p++;
    if (*p != 0xf6 && *p != 0xf7) return 1;
    U32 size = *p == 0xf6 ? 1 : rex & 8 ? 8 : word ? 2 : 4;
    Byte modrm = p[1];
    p += 2;
    U32 mod = modrm >> 6, rm = modrm & 7;
    U64 value = 0;
    if (mod == 3) {
        U32 reg = rm | (rex & 1) << 3;
        value = size == 1 && !rex && reg >= 4 ? ctx->reg[reg - 4] >> 8 : ctx->reg[reg];
    } else {
        U64 at;
        int based = 1;
        if (rm == 4) {
            Byte sib = *p++;
            U32 index = (sib >> 3 & 7) | (rex & 2) << 2, base = sib & 7;
            at = index == 4 ? 0 : ctx->reg[index] << (sib >> 6);
            if (base == 5 && !mod) based = 0;
            else at += ctx->reg[base | (rex & 1) << 3];
        } else if (rm == 5 && !mod) {
            at = (U64)(p + 4); // the instruction has no immediate operand
            based = 0;
        } else {
            at = ctx->reg[rm | (rex & 1) << 3];
        }
        if (mod == 1) at += (int8_t)*p;
        else if (mod == 2 || !based) at += (U64)(int64_t)(int32_t)read32(p);
        duplicate(&value, (const void *)at, size);
    }
    return !(size == 8 ? value : value & ((1ull << size * 8) - 1));
}

void wxe_dispatch_fault(Context *ctx, const U64 *packet) {
    Record record;
    clear(&record, sizeof record);
    record.code = (U32)packet[3];
    record.address = (void *)ctx->rip;
    record.count = (U32)packet[4];
    record.params[0] = packet[5];
    record.params[1] = packet[6];
    if (record.code == 0xc0000094u && !zero_divisor(ctx))
        record.code = 0xc0000095u; // STATUS_INTEGER_OVERFLOW
    else if (record.code == 0xc0000090u)
        record.code = float_code(ctx->fx[2]);
    else if (record.code == 0xc00002b5u) {
        record.code = float_code(ctx->mxcsr & ~(ctx->mxcsr >> 7) & 0x3f);
        record.count = 0;
    }
    dispatch_exception(ctx, 3, &record);
}

// The C++ runtime leaves a catch block through this record. Its callback
// runs on the abandoned stack and returns the address to continue at.
__declspec(noreturn) void wxe_restore_consolidated(Context *ctx, Record *record) {
    enum { BAD_TARGET = 0xc0000029u };
    Image image;
    if (!record->count || record->count > 15 || !image_at(record->params[0], &image) ||
        !executable(&image, record->params[0]))
        fatal(BAD_TARGET);
    U64 sp;
    ctx->rip = wxe_consolidate((U64 (*)(Record *))record->params[0], record, &sp);
    wxe_resume_dispatch(ctx);
}

#include "dbghelp.h"

// The caller's frames are described by its own context at this call.
EXPORT __declspec(noreturn) void RtlUnwind(void *, void *, Record *, void *);
// Leave the __try blocks up to `target` in the function of `frame`.
EXPORT __declspec(noreturn) void _local_unwind(void *frame, void *target) { RtlUnwind(frame, target, NULL, NULL); }
EXPORT __declspec(noreturn) void RtlUnwind(void *frame, void *target, Record *record, void *value) {
    Context ctx;
    RtlUnwindEx((U64)frame, (U64)target, record, (U64)value, &ctx, NULL);
}
