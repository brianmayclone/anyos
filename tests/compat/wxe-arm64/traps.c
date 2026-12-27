// SPDX-License-Identifier: MIT
// The numbers of `brk` that compilers use, and CONTEXT_ALL with its X18 bit.
#include "../../../libs/libwxecore/arm64/seh.h"
__declspec(dllimport) void RtlCaptureContext(Context *);
__declspec(dllimport) void RtlRestoreContext(Context *, Record *);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(U32);

__asm__(".text\n"
        ".p2align 2\n.globl divide\ndivide: brk #0xf004\nret\n"
        ".globl assertion\nassertion: brk #0xf001\nret\n"
        ".globl breakpoint\nbreakpoint: brk #0xf000\nret\n");
extern void divide(void), assertion(void), breakpoint(void);

static __declspec(noinline) U32 code_of(void (*trap)(void)) {
    volatile U32 code = 0;
    __try {
        trap();
    } __except (code = _exception_code(), 1) {
    }
    return code;
}

static int restores_all(void) {
    static volatile int turns;
    U64 teb, after;
    Context context;
    __asm__ volatile("mov %0, x18" : "=r"(teb));
    RtlCaptureContext(&context);
    if (++turns == 1) {
        context.flags = 0x40001f; // CONTEXT_ALL
        context.x[18] = 0x1234;
        RtlRestoreContext(&context, 0);
    }
    __asm__ volatile("mov %0, x18" : "=r"(after));
    return turns == 2 && after == teb;
}

void mainCRTStartup(void) {
    U32 status = 42;
    if (code_of(divide) != 0xc0000094) status = 50;
    else if (code_of(assertion) != 0xc0000420) status = 51;
    else if (code_of(breakpoint) != 0x80000003) status = 52;
    else if (!restores_all()) status = 53;
    ExitProcess(status);
}
