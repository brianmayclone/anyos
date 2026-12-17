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
typedef struct Frame Frame;
typedef int(__cdecl *Handler)(Record *, Frame *, Context *, void *);
struct Frame {
    Frame *outer;
    Handler handler;
};
typedef struct {
    u32 edi, esi, ebp, esp, ebx, edx, ecx, eax, flags, ret, code, options, count;
    const u32 *args;
} Saved;
int __stdcall UnhandledExceptionFilter(void *);
__declspec(noreturn) void __stdcall ExitProcess(u32);
void __stdcall OutputDebugStringA(const char *);

static void report(u32 code) {
    char text[] = "WXE32: unhandled exception 0x00000000\n";
    for (unsigned i = 0; i < 8; i++)
        text[sizeof text - 3 - i] = "0123456789ABCDEF"[(code >> (i * 4)) & 15];
    OutputDebugStringA(text);
}
void dispatch_raised(Saved *s) {
    Record r = {s->code, s->options & 1, 0, s->ret, 0, {0}};
    if (s->args) {
        r.count = s->count > 15 ? 15 : s->count;
        for (u32 i = 0; i < r.count; i++)
            r.args[i] = s->args[i];
    }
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

    u32 low = DWORD(teb() + 8), high = DWORD(teb() + 4);
    int resume = 0;
    // FS:[0] points to the most recently installed registration. Each
    // older record must reside above it on this thread's downward stack.
    for (Frame *frame = PTR(DWORD(teb())); U(frame) != UINT32_MAX;) {
        if (U(frame) < low || high < 8 || U(frame) > high - 8 || (U(frame) & 3) || !frame->handler) {
            r.flags |= 8;
            break;
        }
        low = U(frame + 1);
        Frame *outer = frame->outer, *dispatcher = NULL;
        int disposition = frame->handler(&r, frame, &c, &dispatcher);
        if (disposition == 0) {
            resume = 1;
            break;
        }
        if (disposition != 1) {
            report(0xc0000026);
            ExitProcess(0xc0000026);
        }
        frame = outer;
    }
    void *info[] = {&r, &c};
    if (!resume)
        resume = UnhandledExceptionFilter(info) == -1;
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
