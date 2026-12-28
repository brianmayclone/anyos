// SPDX-License-Identifier: MIT
// GetThreadContext and SetThreadContext for a thread that computes, one that
// waits and one that has not started.
typedef unsigned int DWORD;
typedef unsigned long long QWORD;
typedef void *HANDLE;
typedef struct __attribute__((aligned(16))) {
    DWORD flags, cpsr;
    QWORD x[31], sp, pc;
    struct { QWORD low, high; } v[32];
    DWORD fpcr, fpsr, bcr[8];
    QWORD bvr[8];
    DWORD wcr[2];
    QWORD wvr[2];
} CONTEXT;
_Static_assert(sizeof(CONTEXT) == 0x390 && __builtin_offsetof(CONTEXT, v) == 0x110, "ARM64 CONTEXT");

#define IMPORT __declspec(dllimport)
IMPORT HANDLE CreateThread(void *, QWORD, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT HANDLE CreateEventW(void *, int, int, const void *);
IMPORT int SetEvent(HANDLE);
IMPORT DWORD SuspendThread(HANDLE);
IMPORT DWORD ResumeThread(HANDLE);
IMPORT int GetThreadContext(HANDLE, CONTEXT *);
IMPORT int SetThreadContext(HANDLE, const CONTEXT *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT DWORD GetLastError(void);
IMPORT __declspec(noreturn) void ExitThread(DWORD);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

enum {
    ARM64 = 0x400000, CONTROL = ARM64 | 1, FULL = ARM64 | 7, DEBUG = ARM64 | 8, ALL = ARM64 | 31,
    SERVICE_ACTIVE = 0x10000000, REQUEST = 0x40000000,
    ROUNDS = 40, SVC = 0xd4000001
};
#define REPORTING 0x80000000u
#define INTEGER_MARK 0x1122334455667788ULL
#define VECTOR_MARK 0x99aabbccddeeff00ULL
#define NEW_INTEGER 0x0123456789abcdefULL
#define NEW_VECTOR 0xfedcba9876543210ULL

static volatile QWORD worker_teb;
static QWORD results[2];
static HANDLE event;

// Counts in X20 until somebody moves it to `spin_end`.
DWORD spin(void *);
extern char spin_loop[], spin_end[];
__asm__(".text\n.p2align 2\n.globl spin\nspin:\n"
        "stp x29, x30, [sp, #-64]!\nstp x19, x20, [sp, #16]\nstr d8, [sp, #32]\n"
        "str x18, [x0]\n"
        "movz x19, #0x7788\nmovk x19, #0x5566, lsl #16\nmovk x19, #0x3344, lsl #32\nmovk x19, #0x1122, lsl #48\n"
        "movz x9, #0xff00\nmovk x9, #0xddee, lsl #16\nmovk x9, #0xbbcc, lsl #32\nmovk x9, #0x99aa, lsl #48\n"
        "fmov d8, x9\nmov x20, #0\n"
        ".globl spin_loop\nspin_loop:\nadd x20, x20, #1\nb spin_loop\n"
        ".globl spin_end\nspin_end:\n"
        "str x19, [x0, #8]\nstr d8, [x0, #16]\n"
        "ldr d8, [sp, #32]\nldp x19, x20, [sp, #16]\nldp x29, x30, [sp], #64\n"
        "mov w0, #42\nret\n");

static void check(int fine, DWORD code) {
    if (!fine) ExitProcess(code);
}

static void ends_with_42(HANDLE thread, DWORD code) {
    DWORD status = 0;
    check(WaitForSingleObject(thread, 20000) == 0, code);
    check(GetExitCodeThread(thread, &status) && status == 42, code + 1);
    CloseHandle(thread);
}

static void computing(void) {
    static volatile QWORD shared[3];
    shared[0] = 0;
    HANDLE thread = CreateThread(0, 0, spin, (void *)shared, 0, 0);
    check(thread != 0, 51);
    while (!shared[0]) WaitForSingleObject(event, 1);
    CONTEXT first = {.flags = ALL}, second = {.flags = CONTROL};
    // The mark is written a few instructions after the environment block.
    do {
        check(SuspendThread(thread) == 0, 52);
        check(GetThreadContext(thread, &first), 53);
        if (first.pc >= (QWORD)spin_loop) break;
        check(ResumeThread(thread) == 1, 54);
    } while (1);
    check(first.pc < (QWORD)spin_end && first.sp % 16 == 0, 55);
    check(first.x[19] == INTEGER_MARK && first.v[8].low == VECTOR_MARK, 56);
    check(first.x[18] == shared[0] && first.x[0] == (QWORD)shared, 57);
    // It stands still, and only the parts asked for are written.
    second.x[20] = 77;
    second.v[8].low = 78;
    check(GetThreadContext(thread, &second) && second.pc == first.pc && second.sp == first.sp, 58);
    check(second.x[20] == 77 && second.v[8].low == 78 && second.flags == CONTROL, 59);
    first.x[19] = NEW_INTEGER;
    first.v[8].low = NEW_VECTOR;
    first.x[18] = 1; // stays the environment block
    first.pc = (QWORD)spin_end;
    check(SetThreadContext(thread, &first), 60);
    check(ResumeThread(thread) == 1, 61);
    ends_with_42(thread, 62);
    check(shared[1] == NEW_INTEGER && shared[2] == NEW_VECTOR, 64);
}

static DWORD waiting_thread(void *arg) {
    *(volatile DWORD *)arg = 1;
    return WaitForSingleObject(event, 20000) == 0 ? 42 : 65;
}

static void waiting(void) {
    volatile DWORD started = 0;
    HANDLE thread = CreateThread(0, 0, waiting_thread, (void *)&started, 0, 0);
    check(thread != 0, 66);
    while (!started) WaitForSingleObject(thread, 1);
    WaitForSingleObject(thread, 30);
    check(SuspendThread(thread) == 0, 67);
    CONTEXT context = {.flags = FULL | REQUEST};
    check(GetThreadContext(thread, &context), 68);
    check(context.flags == (FULL | REQUEST | REPORTING | SERVICE_ACTIVE), 69);
    check(((DWORD *)context.pc)[-1] == SVC, 70);
    // Written back unchanged, with the flags it came with.
    check(SetThreadContext(thread, &context), 71);
    check(ResumeThread(thread) == 1 && SetEvent(event), 72);
    ends_with_42(thread, 73);
}

static DWORD never(void *arg) {
    (void)arg;
    return 75;
}

static void other_start(void) {
    ExitThread(42);
}

static void unstarted(void) {
    HANDLE thread = CreateThread(0, 0, never, 0, 4, 0); // CREATE_SUSPENDED
    CONTEXT context = {.flags = CONTROL};
    check(thread && GetThreadContext(thread, &context) && context.pc && context.sp, 76);
    context.pc = (QWORD)other_start;
    check(SetThreadContext(thread, &context), 77);
    check(ResumeThread(thread) == 1, 78);
    ends_with_42(thread, 79);
}

static void refused(HANDLE thread, CONTEXT *context, int set, DWORD error, DWORD code) {
    int done = set ? SetThreadContext(thread, context) : GetThreadContext(thread, context);
    check(!done && GetLastError() == error, code);
}

static void errors(void) {
    static CONTEXT context;
    HANDLE thread = CreateThread(0, 0, waiting_thread, results, 4, 0);
    check(thread != 0, 81);
    context.flags = 0x100000 | 7; // of x86-64
    refused(thread, &context, 0, 87, 82);
    context.flags = FULL;
    refused((HANDLE)0x7ffc, &context, 0, 6, 83);
    refused(thread, 0, 0, 998, 84);
    context.flags = CONTROL;
    check(GetThreadContext(thread, &context), 85);
    QWORD pc = context.pc;
    context.pc = 0xffff000000080000; // of the kernel
    refused(thread, &context, 1, 87, 86);
    context.pc = pc + 2;
    refused(thread, &context, 1, 87, 87);
    context.pc = pc, context.sp += 8;
    refused(thread, &context, 1, 87, 88);
    context.flags = DEBUG, context.bcr[0] = 1;
    refused(thread, &context, 1, 50, 89);
    SetEvent(event);
    check(ResumeThread(thread) == 1, 90);
    ends_with_42(thread, 91);
}

void mainCRTStartup(void) {
    event = CreateEventW(0, 0, 0, 0);
    check(event != 0, 50);
    for (int i = 0; i < ROUNDS; i++) computing();
    for (int i = 0; i < 4; i++) waiting(), unstarted();
    errors();
    ExitProcess(42);
}
