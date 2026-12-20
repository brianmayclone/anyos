// SPDX-License-Identifier: MIT
// Dispatch software exceptions in the calling PE32 thread, entirely at CPL3.
#include "runtime.h"

typedef struct {
    u32 code, flags, nested, address, count, args[15];
} Record;
typedef struct {
    u32 flags, debug[6], fp[28], gs, fs, es, ds, edi, esi, ebx, edx, ecx, eax;
    u32 ebp, eip, cs, eflags, esp, ss, extended[128];
} Context;
_Static_assert(sizeof(Context) == 716 && offsetof(Context, eip) == 184, "i386 CONTEXT");
typedef struct {
    Record *record;
    Context *context;
} Pointers;
typedef int (__stdcall *Filter)(Pointers *);
#include "vectored.h"

typedef struct Frame Frame;
typedef int(__cdecl *Handler)(Record *, Frame *, Context *, void *);
struct Frame {
    Frame *outer;
    Handler handler;
};
typedef struct {
    Frame registration;
    Frame *protected_frame;
} HandlerScope;
typedef struct {
    u32 edi, esi, ebp, esp, ebx, edx, ecx, eax, flags, ret, code, options, count;
    const u32 *args;
} Saved;
int __stdcall UnhandledExceptionFilter(void *);
__declspec(noreturn) void __stdcall ExitProcess(u32);
void __stdcall OutputDebugStringA(const char *);

// PE32 has a fixed committed stack and no separate overflow recovery
// reserve. Reporting an increase would promise unavailable dispatch space.
int WIN(SetThreadStackGuarantee, 4) SetThreadStackGuarantee(u32 *bytes) {
    if (!bytes) {
        SetLastError(87);
        return 0;
    }
    if (*bytes) {
        SetLastError(50);
        return 0;
    }
    return 1;
}

static void report(u32 code) {
    char text[] = "WXE32: unhandled exception 0x00000000\n";
    for (unsigned i = 0; i < 8; i++)
        text[sizeof text - 3 - i] = "0123456789ABCDEF"[(code >> (i * 4)) & 15];
    OutputDebugStringA(text);
}
static Context capture(const Saved *s) {
    Context c = {0};
    c.flags = 0x10007;
    c.edi = s->edi;
    c.esi = s->esi;
    c.ebp = s->ebp;
    c.ebx = s->ebx;
    c.edx = s->edx;
    c.ecx = s->ecx;
    c.eax = s->eax;
    c.eflags = s->flags;
    c.eip = s->ret;
    c.esp = U(s + 1);
#define SEG(seg) __asm__ volatile("movw %%" #seg ",%0" : "=r"(*(u16 *)&c.seg))
    SEG(cs);
    SEG(ss);
    SEG(es);
    SEG(ds);
    SEG(fs);
    SEG(gs);
#undef SEG

    return c;
}

// A language handler may unwind to its own frame, restore the previous
// head of the chain and raise another exception from the catch block.
// The saved head must be a dispatcher registration, distinct from the
// target. Otherwise reconnecting the two creates a self-referencing list.
static int __cdecl nested_exception(Record *record, Frame *frame, Context *context, void *dispatcher) {
    (void)context;
    if (record->flags & (2 | 4)) // unwinding or exiting
        return 1;
    *(Frame **)dispatcher = ((HandlerScope *)frame)->protected_frame;
    return 2; // ExceptionNestedException
}

static __declspec(noinline) int invoke_handler(Record *record, Frame *frame, Context *context,
                                             Frame **dispatcher) {
    HandlerScope scope = {{PTR(DWORD(teb())), nested_exception}, frame};
    __asm__ volatile("movl %0,%%fs:0" : : "r"(&scope) : "memory");
    int result = frame->handler(record, frame, context, dispatcher);
    // RtlUnwind may already have removed this registration. Never
    // restore the old head over a live unwind target.
    Frame *head;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(head) : : "memory");
    if (head == &scope.registration)
        __asm__ volatile("movl %0,%%fs:0" : : "r"(scope.registration.outer) : "memory");
    return result;
}

void dispatch_raised(Saved *s) {
    Record r = {s->code, s->options & 1, 0, s->ret, 0, {0}};
    if (s->args) {
        r.count = s->count > 15 ? 15 : s->count;
        for (u32 i = 0; i < r.count; i++)
            r.args[i] = s->args[i];
    }
    Context c = capture(s);
    u32 low = DWORD(teb() + 8), high = DWORD(teb() + 4);
    Pointers info = {&r, &c};
    int resume = dispatch_vectors(&info);
    Frame *nested = NULL;
    // FS:[0] points to the most recently installed registration. Each
    // older record must reside above it on this thread's downward stack.
    for (Frame *frame = PTR(DWORD(teb())); !resume && U(frame) != UINT32_MAX;) {
        if (U(frame) < low || high < 8 || U(frame) > high - 8 || (U(frame) & 3) || !frame->handler) {
            r.flags |= 8;
            break;
        }
        low = U(frame + 1);
        Frame *outer = frame->outer, *dispatcher = NULL;
        int disposition = invoke_handler(&r, frame, &c, &dispatcher);
        if (frame == nested) {
            r.flags &= ~0x10u;
            nested = NULL;
        }
        if (disposition == 0) {
            resume = 1;
            break;
        }
        if (disposition == 2 && U(dispatcher) >= low && U(dispatcher) <= high - 8 &&
            !(U(dispatcher) & 3)) {
            r.flags |= 0x10; // EXCEPTION_NESTED_CALL
            if (U(dispatcher) > U(nested))
                nested = dispatcher;
        } else if (disposition != 1) {
            report(0xc0000026);
            ExitProcess(0xc0000026);
        }
        frame = outer;
    }
    if (!resume)
        resume = UnhandledExceptionFilter(&info) == -1;
    if (!resume) {
        report(r.code);
        ExitProcess(r.code);
    }
    if (r.flags & 1) {
        report(0xc0000025);
        ExitProcess(0xc0000025);
    }
    if (c.esp != U(s + 1)) {
        report(0xc0000028);
        ExitProcess(0xc0000028);
    }
    s->edi = c.edi;
    s->esi = c.esi;
    s->ebp = c.ebp;
    s->ebx = c.ebx;
    s->edx = c.edx;
    s->ecx = c.ecx;
    s->eax = c.eax;
    s->flags = c.eflags;
    s->ret = c.eip;
}

// No CRT signal handler is installed in this runtime. Leave the exception
// available to outer SEH frames and the application's unhandled filter.
CRT int _seh_filter_exe(u32 code, void *info) {
    (void)code;
    (void)info;
    return 0; // EXCEPTION_CONTINUE_SEARCH
}

// RtlUnwind receives four DWORD arguments in the same stack slots as
// RaiseException. Unlink each visited registration after its handler has
// run. A target frame stays installed for the language-specific catch.
void dispatch_unwind(Saved *s) {
    Frame *target = PTR(s->code);
    u32 ip = s->options, value = U(s->args);
    Record local = {0xc0000027, 0, 0, s->ret, 0, {0}};
    Record *record = s->count ? PTR(s->count) : &local;
    Context c = capture(s);
    c.eax = value;
    record->flags |= 2;
    if (!target)
        record->flags |= 4;
    u32 low = DWORD(teb() + 8), high = DWORD(teb() + 4);
    Frame *frame = PTR(DWORD(teb()));
    while (frame != target && U(frame) != UINT32_MAX) {
        if (U(frame) < low || high < 8 || U(frame) > high - 8 || (U(frame) & 3) || !frame->handler ||
            (target && U(frame) > U(target))) {
            report(0xc0000029);
            ExitProcess(0xc0000029);
        }
        low = U(frame + 1);
        Frame *outer = frame->outer, *dispatcher = NULL;
        int disposition = frame->handler(record, frame, &c, &dispatcher);
        if (disposition == 3 && dispatcher && U(dispatcher) >= low && U(dispatcher) <= high - 8 &&
            !(U(dispatcher) & 3)) {
            outer = dispatcher->outer;
            low = U(dispatcher + 1);
        } else if (disposition != 1) {
            report(0xc0000026);
            ExitProcess(0xc0000026);
        }
        frame = outer;
        DWORD(teb()) = U(frame);
    }
    if (!target) {
        report(record->code);
        ExitProcess(record->code);
    }
    if (frame != target) {
        report(0xc0000029);
        ExitProcess(0xc0000029);
    }
    s->eax = value;
    if (ip)
        s->ret = ip;
}
