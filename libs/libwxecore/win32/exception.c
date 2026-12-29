// SPDX-License-Identifier: MIT
// Dispatch software exceptions and registered data faults entirely at CPL3.
#include "exception32.h"

typedef int (__stdcall *Filter)(Pointers *);
#include "vectored.h"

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
int __stdcall GetModuleHandleExW(u32, const u16 *, u32 *);
u32 __stdcall GetModuleFileNameW(u32, u16 *, u32);

static void report(u32 code) {
    char text[] = "WXE32: unhandled exception 0x00000000\n";
    for (unsigned i = 0; i < 8; i++)
        text[sizeof text - 3 - i] = "0123456789ABCDEF"[(code >> (i * 4)) & 15];
    OutputDebugStringA(text);
}
static char *put_hex(char *to, u32 value) {
    for (int shift = 28; shift >= 0; shift -= 4)
        *to++ = "0123456789ABCDEF"[value >> shift & 15];
    return to;
}
// Addresses change with every start. A file and a place in it do not.
static void report_module(const Context *c, u32 caller) {
    const u32 places[] = {c->eip, caller};
    const u32 registers[] = {c->eax, c->ebx, c->ecx, c->edx, c->esi, c->edi, c->esp, c->ebp};
    for (unsigned i = 0; i < 2; i++) {
        u16 path[260];
        u32 module = 0, n = 0;
        if (places[i] && GetModuleHandleExW(4 | 2, PTR(places[i]), &module))
            n = GetModuleFileNameW(module, path, 260);
        if (!n || n >= 260)
            continue;
        char text[100] = "WXE32: ", *to = text + 7;
        for (const char *what = i ? "called from " : "in "; *what;)
            *to++ = *what++;
        u32 name = n;
        while (name && path[name - 1] != '\\')
            name--;
        for (; name < n && to < text + 80; name++)
            *to++ = path[name] < 128 ? (char)path[name] : '?';
        *to++ = '+';
        to = put_hex(to, places[i] - module);
        *to++ = '\n';
        *to = 0;
        OutputDebugStringA(text);
    }
    char text[128] = "WXE32: ax bx cx dx si di sp bp:", *to = text + 31;
    for (unsigned i = 0; i < 8; i++) {
        *to++ = ' ';
        to = put_hex(to, registers[i]);
    }
    *to++ = '\n';
    *to = 0;
    OutputDebugStringA(text);
}
// Name the faulting instruction, the data address and the caller chain.
// Every frame pointer is range-checked against the current stack.
static void report_context(const Record *r, const Context *c) {
    static const char digits[] = "0123456789ABCDEF";
    u32 low = DWORD(teb() + 8), high = DWORD(teb() + 4), frame = c->ebp;
    u32 values[12] = {c->eip, r->count > 1 ? r->args[1] : 0};
    unsigned count = 2;
    // A call to an empty address has not built a frame. Its return address is
    // still on top of the stack.
    if (c->eip < 0x10000 && !(c->esp & 3) && c->esp >= low && c->esp < high)
        values[count++] = DWORD(c->esp);
    while (count < 12 && !(frame & 3) && frame >= low && high >= 8 && frame <= high - 8) {
        values[count++] = DWORD(frame + 4);
        u32 outer = DWORD(frame);
        if (outer <= frame)
            break;
        frame = outer;
    }
    char text[160] = "WXE32: at, data, callers:";
    unsigned n = 25;
    for (unsigned i = 0; i < count; ++i) {
        text[n++] = ' ';
        for (int shift = 28; shift >= 0; shift -= 4)
            text[n++] = digits[values[i] >> shift & 15];
    }
    text[n++] = '\n';
    text[n] = 0;
    OutputDebugStringA(text);
    report_module(c, count > 2 ? values[2] : 0);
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

static void dispatch(Saved *s, int fault);
__declspec(noreturn) void wxe_continue(const Context *, const void *fx);

// The kernel supplies the access kind and fault address as values, never
// pointers into kernel memory. Build ExceptionInformation on the user stack.
void dispatch_access(Saved *s) {
    u32 args[2] = {s->count, U(s->args)};
    s->flags = s->options;
    s->options = 0;
    // Access violations and stack overflows name the access and the address,
    // a breakpoint has one parameter.
    s->count = s->code == 0xc0000005 || s->code == 0xc00000fd ? 2 : s->code == 0x80000003;
    s->args = args;
    dispatch(s, 1);
}

void dispatch_raised(Saved *s) { dispatch(s, 0); }

static void dispatch(Saved *s, int fault) {
    Record r = {s->code, s->options & 1, 0, s->ret, 0, {0}};
    if (s->args) {
        r.count = s->count > 15 ? 15 : s->count;
        for (u32 i = 0; i < r.count; i++)
            r.args[i] = s->args[i];
    }
    Context c = capture(s);
    // capture_fx aligns the saved register block down before FXSAVE.
    u8 *fx = PTR((U(s) & ~15u) - 512);
    c.flags |= 0x28; // FLOATING_POINT and EXTENDED_REGISTERS
    wxe_read_fp(&c, fx);
    u32 low = DWORD(teb() + 8), high = DWORD(teb() + 4);
    Pointers info = {&r, &c};
    int resume = dispatch_vectors(&vectors, &info);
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
    if (resume) dispatch_vectors(&continue_vectors, &info);
    if (!resume)
        resume = UnhandledExceptionFilter(&info) == -1;
    if (!resume && fault && DWORD(teb()) == UINT32_MAX) {
        // No handler was ever installed. Repeat the instruction, so that the
        // kernel reports the crash with the original registers.
        wxe_call(0x319, 2, c.eip, 0, 0);
        resume = 1;
    }
    if (!resume) {
        report(r.code);
        report_context(&r, &c);
        ExitProcess(r.code);
    }
    if (r.flags & 1) {
        report(0xc0000025);
        ExitProcess(0xc0000025);
    }
    wxe_write_fp(fx, &c);
    if (c.esp != U(s + 1)) {
        // IRETD and two saved registers need five words below ESP.
        // Re-read StackLimit because the frame walk advanced low.
        u32 limit = DWORD(teb() + 8);
        if (c.esp >= 20 && c.esp - 20 >= limit && c.esp <= high &&
            (c.esp <= U(&c) || c.esp - 20 >= U(&c + 1)))
            wxe_continue(&c, fx);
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
// i386 always returns to the caller. The target address, which other
// architectures jump to, is only a hint here, and some callers pass an
// address that must never run.
void dispatch_unwind(Saved *s) {
    Frame *target = PTR(s->code);
    u32 value = U(s->args);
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
}

// MSVC x86 SEH3. The registration starts at EBP-16. The word immediately
// below it is the compiler's GetExceptionInformation() slot. Filter and
// cleanup funclets address locals through the original function's EBP.
typedef struct {
    int parent;
    int (__cdecl *filter)(Pointers *);
    void (__cdecl *body)(void);
} Seh3Scope;
typedef struct {
    Frame registration;
    const Seh3Scope *table;
    int level;
    u32 saved_ebp;
} Seh3Frame;
_Static_assert(offsetof(Seh3Frame, saved_ebp) == 16 && sizeof(Seh3Scope) == 12, "SEH3 ABI");

// A compiler funclet is allowed to use the containing function's saved
// registers. Protect the dispatcher's registers on the returning paths.
__declspec(naked) int __cdecl wxe_seh_call(u32 entry, u32 base, Pointers *info) {
    __asm__ volatile(
        "pushl %ebp; pushl %ebx; pushl %esi; pushl %edi\n"
        "movl 24(%esp), %ebp\n"
        "pushl 28(%esp)\n"
        "call *24(%esp)\n"
        "addl $4, %esp\n"
        "popl %edi; popl %esi; popl %ebx; popl %ebp; retl");
}

static const Seh3Scope *seh3_scope(Seh3Frame *frame, int level) {
    // Each enclosing scope precedes its children. Reject cycles instead
    // of looping indefinitely in a damaged registration.
    if (!frame->table || level < 0 ||
        (u32)level >= (UINT32_MAX - U(frame->table)) / sizeof(Seh3Scope))
        ExitProcess(0xc0000029);
    const Seh3Scope *s = &frame->table[level];
    if (s->parent < -1 || s->parent >= level || !s->body)
        ExitProcess(0xc0000029);
    return s;
}

static void seh3_unwind(Seh3Frame *frame, int stop) {
    while (frame->level != stop) {
        const Seh3Scope *s = seh3_scope(frame, frame->level);
        // Advance before entering __finally so a second exception cannot
        // run the same cleanup again.
        frame->level = s->parent;
        if (!s->filter)
            wxe_seh_call(U(s->body), U(&frame->saved_ebp), NULL);
    }
}

CRT int __cdecl _except_handler3(Record *record, Frame *registration, Context *context, void *dispatcher) {
    __asm__ volatile("cld" : : : "cc");
    (void)dispatcher;
    Seh3Frame *frame = (Seh3Frame *)registration;
    if (record->flags & (2 | 4)) {
        seh3_unwind(frame, -1);
        return 1;
    }
    Pointers info = {record, context};
    DWORD(U(frame) - 4) = U(&info);
    for (int level = frame->level; level != -1;) {
        const Seh3Scope *s = seh3_scope(frame, level);
        if (s->filter) {
            int result = wxe_seh_call(U(s->filter), U(&frame->saved_ebp), &info);
            if (result == -1)
                return 0; // ExceptionContinueExecution
            if (result == 1) {
                // Use a separate unwind record to preserve the original
                // exception seen by the catch block.
                RtlUnwind(frame, NULL, NULL, 0);
                seh3_unwind(frame, level);
                frame->level = s->parent;
                wxe_seh_call(U(s->body), U(&frame->saved_ebp), NULL);
                // __except transfers control into its enclosing function.
                ExitProcess(0xc0000026);
            }
        }
        level = s->parent;
    }
    return 1; // ExceptionContinueSearch
}

// Follow the frame pointers, as i386 programs carry no unwind tables. Code
// without a frame pointer hides its caller. Every link must lead further up
// the stack of this thread.
u16 WIN(RtlCaptureStackBackTrace, 16) RtlCaptureStackBackTrace(u32 skip, u32 count, void **frames, u32 *hash) {
    const u32 *frame = __builtin_frame_address(0);
    u32 high = DWORD(teb() + 4), low = U(frame), used = 0, sum = 0;
    while (frames && used < count && used < 0xffff && !(U(frame) & 3) && U(frame) >= low && U(frame) < high - 8) {
        if (!frame[1]) break;
        if (skip) --skip;
        else {
            sum += frame[1];
            frames[used++] = PTR(frame[1]);
        }
        low = U(frame + 2);
        frame = PTR(frame[0]);
    }
    if (hash) *hash = sum;
    return (u16)used;
}
