// SPDX-License-Identifier: MIT
// Processor exceptions and stack overflows reach the handlers of the program,
// with registers intact and enough stack left to run them.
#include <stdint.h>
typedef uintptr_t P;
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API P GetStdHandle(U);
API int WriteFile(P, const void *, U, U *, void *);
API P CreateThread(void *, P, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(P, U);
API int GetExitCodeThread(P, U *);
API int SetThreadStackGuarantee(U *);
API void GetCurrentThreadStackLimits(P *, P *);
API P VirtualQuery(const void *, void *, P);
API void *AddVectoredExceptionHandler(U, void *);
__declspec(dllimport) int _resetstkoflw(void);
typedef struct { U code, flags; void *nested, *address; U count; P params[15]; } Record;
#ifdef _M_X64
typedef struct __declspec(align(16)) {
    uint64_t home[6]; U flags, mxcsr; uint16_t seg[6]; U eflags;
    uint64_t debug[6], ax, cx, dx, bx, sp, bp, si, di, r[8], ip;
    unsigned char fx[512], more[464];
} Context;
#define TEB_WORD(at32, at64, out) __asm__ volatile("movq %%gs:" #at64 ", %0" : "=r"(out))
API void RtlCaptureContext(Context *);
API void RtlRestoreContext(Context *, void *);
#else
typedef struct {
    U flags, debug[6], fp[28], gs, fs, es, ds, di, si, bx, dx, cx, ax, bp, ip, cs, eflags, sp, ss;
    unsigned char more[512];
} Context;
#define TEB_WORD(at32, at64, out) __asm__ volatile("movl %%fs:" #at32 ", %0" : "=r"(out))
#endif
typedef struct { Record *record; Context *context; } Pointers;
typedef struct { P base, allocation; U initial; P size; U state, protection, kind; } Info;

#define CHECK(x) do { ++step; if (!(x)) return step; } while (0)

// The next exception: its record, and how to continue
static struct { U armed, code, count; P params[2], address, ip, sp, skip; U hits; } next;
static int __stdcall vectored(Pointers *p) {
    if (!next.armed) return 0;
    next.code = p->record->code;
    next.count = p->record->count;
    next.params[0] = p->record->params[0];
    next.params[1] = p->record->params[1];
    next.address = (P)p->record->address;
    ++next.hits;
    // A handler may use the vector registers as it likes.
    __asm__ volatile("pxor %%xmm0, %%xmm0; pxor %%xmm7, %%xmm7" ::: "xmm0", "xmm7");
    if (next.ip) {
        p->context->ip = next.ip;
        if (next.sp) p->context->sp = next.sp;
    } else {
        p->context->ip += next.skip;
    }
    return -1;
}
static void expect(P skip) {
    next.armed = 1;
    next.code = next.count = next.hits = 0;
    next.params[0] = next.params[1] = 77;
    next.ip = next.sp = 0;
    next.skip = skip;
}

#ifdef _M_X64
#define SP "rsp"
#define FLAGS_PUSH "pushfq"
#define FLAGS_POP "popfq"
#else
#define SP "esp"
#define FLAGS_PUSH "pushfl"
#define FLAGS_POP "popfl"
#endif

int _fltused = 0; // the compiler asks for it once a program uses floats
static volatile U depth;
#pragma clang optimize off
static U recurse(U n) {
    volatile unsigned char frame[600];
    frame[n % 600] = (unsigned char)n;
    depth = n;
    return recurse(n + 1) + frame[n % 600];
}
#pragma clang optimize on

// Leave the overflowed frames by a changed context, as a runtime would.
static __declspec(noinline) U overflow(void) {
    expect(0);
#ifdef _M_X64
    __asm__ volatile("leaq 1f(%%rip), %%rax; movq %%rax, %0; movq %%rsp, %1; call *%2; 1:"
        : "=m"(next.ip), "=m"(next.sp) : "r"((P)recurse), "c"(1ull)
        : "rax", "rdx", "rbx", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15", "memory", "cc");
#else
    static P sp, bp, bx;
    __asm__ volatile("movl %%ebp, %0; movl %%ebx, %1" : "=m"(bp), "=m"(bx));
    __asm__ volatile("pushl $1; movl $1f, %0; movl %%esp, %1; movl %%esp, %2; call *%3; 1: movl %2, %%esp; popl %%ecx; movl %4, %%ebp; movl %5, %%ebx"
        : "=m"(next.ip), "=m"(next.sp), "=m"(sp) : "a"((P)recurse), "m"(bp), "m"(bx) : "ecx", "edx", "esi", "edi", "memory", "cc");
#endif
    return next.code;
}

static U stack(void) {
    U step = 0, size = 0;
    P low, high, limit;
    Info info;
    GetCurrentThreadStackLimits(&low, &high);
    TEB_WORD(8, 16, limit);
    CHECK(low < limit && limit < (P)&info && high > (P)&info && !(low & 4095));
    CHECK(VirtualQuery((void *)(limit - 1), &info, sizeof info) && info.allocation == low &&
          info.protection == 0x104 && info.state == 0x1000 && info.size == 4096);
    CHECK(VirtualQuery(&info, &info, sizeof info) && info.allocation == low && info.protection == 4);
    for (int round = 0; round < 3; ++round) {
        CHECK(overflow() == 0xc00000fd && next.hits == 1 && next.count == 2 && next.params[0] == 1);
        CHECK(next.params[1] >= limit - 4096 && next.params[1] < limit && depth > 50);
        CHECK(_resetstkoflw() == 1);
        TEB_WORD(8, 16, limit);
        CHECK(low < limit);
    }
    size = 65536; // the previous guarantee comes back, and only a larger one counts
    P before = limit;
    CHECK(SetThreadStackGuarantee(&size) && size == 0);
    TEB_WORD(8, 16, limit);
    CHECK(limit == before + 65536);
    size = 8192;
    CHECK(SetThreadStackGuarantee(&size) && size == 65536);
    size = 0;
    CHECK(SetThreadStackGuarantee(&size) && size == 65536);
    size = 0x7ff00000;
    CHECK(!SetThreadStackGuarantee(&size) && GetLastError() == 87);
    CHECK(!SetThreadStackGuarantee(0) && GetLastError() == 87);
    CHECK(overflow() == 0xc00000fd && next.params[1] >= limit - 4096 && next.params[1] < limit);
    CHECK(_resetstkoflw() == 1 && overflow() == 0xc00000fd && _resetstkoflw() == 1);
    next.armed = 0;
    return 0;
}
static U __stdcall worker(void *unused) { (void)unused; U at = stack(); return at ? 100 + at : 0; }

static U faults(void) {
    U step = 0;
    P value = 5;
    unsigned char before[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16}, after[16];
    expect(2);
#ifdef _M_X64
    __asm__ volatile("movdqu %2, %%xmm7; xorl %%ecx, %%ecx; stc; .byte 0x8b, 0x01; sbbq %%rcx, %%rcx; movdqu %%xmm7, %1"
        : "=c"(value), "=m"(after) : "m"(before) : "rax", "xmm7", "cc");
#else
    __asm__ volatile("movdqu %2, %%xmm7; xorl %%ecx, %%ecx; stc; .byte 0x8b, 0x01; sbbl %%ecx, %%ecx; movdqu %%xmm7, %1"
        : "=c"(value), "=m"(after) : "m"(before) : "eax", "xmm7", "cc");
#endif
    CHECK(next.hits == 1 && next.code == 0xc0000005 && next.count == 2 && !next.params[0] && !next.params[1]);
    CHECK(value == (P)-1); // the carry flag survived
    for (int i = 0; i < 16; ++i) if (after[i] != before[i]) return 90;
    static const U locked = 1; // in a read-only section
    expect(2);
    __asm__ volatile(".byte 0x89, 0x01" :: "a"(3), "c"(&locked) : "memory");
    CHECK(next.code == 0xc0000005 && next.params[0] == 1 && next.params[1] == (P)&locked);
    expect(1);
    __asm__ volatile("int3");
    CHECK(next.code == 0x80000003 && next.count == 1 && *(unsigned char *)next.address == 0xcc);
    expect(2);
    __asm__ volatile("ud2");
    CHECK(next.code == 0xc000001d && !next.count);
    U low, high;
    expect(2);
    __asm__ volatile(".byte 0xf7, 0xf1" : "=a"(low), "=d"(high) : "a"(1), "d"(0), "c"(0) : "cc");
    CHECK(next.code == 0xc0000094);
    expect(2);
    __asm__ volatile(".byte 0xf7, 0xf1" : "=a"(low), "=d"(high) : "a"(1), "d"(9), "c"(2) : "cc");
#ifdef _M_X64
    CHECK(next.code == 0xc0000095);
#else
    CHECK(next.code == 0xc0000094 || next.code == 0xc0000095);
#endif
    expect(0);
    __asm__ volatile(FLAGS_PUSH "; orl $0x100, (%%" SP "); " FLAGS_POP "; nop; nop" ::: "cc", "memory");
    CHECK(next.code == 0x80000004 && next.hits == 1);
#if defined(_M_X64) && !defined(NO_FLOAT_TRAPS)
    // An unmasked floating-point exception arrives masked in the handler.
    U mxcsr = 0x1f80 & ~0x200u;
    expect(4);
    __asm__ volatile("ldmxcsr %0; .byte 0xf3, 0x0f, 0x5e, 0xc1" : : "m"(mxcsr), "Yz"(1.0f), "x"(0.0f) : );
    mxcsr = 0x1f80;
    __asm__ volatile("ldmxcsr %0" : : "m"(mxcsr));
    CHECK(next.code == 0xc000008e);
#else
    ++step;
#endif
#ifdef _M_X64
    expect(3); // non-canonical address: no address is known
    __asm__ volatile(".byte 0x48, 0x8b, 0x01" : : "c"(0x1000000000000ull) : "rax");
    CHECK(next.code == 0xc0000005 && !next.params[0] && next.params[1] == ~0ull);
#endif
    // A call to address zero. The return address is on top of the stack.
    P back;
    expect(0);
#ifdef _M_X64
    __asm__ volatile("leaq 1f(%%rip), %0; movq %0, %1; movq %%rsp, %2; xorl %%ecx, %%ecx; call *%%rcx; 1:"
        : "=&r"(back), "=m"(next.ip), "=m"(next.sp) : : "rcx", "memory", "cc");
#else
    __asm__ volatile("movl $1f, %0; movl %0, %1; movl %%esp, %2; xorl %%ecx, %%ecx; call *%%ecx; 1:"
        : "=&r"(back), "=m"(next.ip), "=m"(next.sp) : : "ecx", "memory", "cc");
#endif
    CHECK(next.code == 0xc0000005 && !next.address && !next.params[1] && (!next.params[0] || next.params[0] == 8));
    // A page of the stack that nothing has touched yet must not run either.
    P unused = ((P)&back - 0x9000) & ~(P)4095;
    expect(0);
#ifdef _M_X64
    __asm__ volatile("leaq 1f(%%rip), %0; movq %0, %1; movq %%rsp, %2; call *%%rcx; 1:"
        : "=&r"(back), "=m"(next.ip), "=m"(next.sp) : "c"(unused) : "memory", "cc");
#else
    __asm__ volatile("movl $1f, %0; movl %0, %1; movl %%esp, %2; call *%%ecx; 1:"
        : "=&r"(back), "=m"(next.ip), "=m"(next.sp) : "c"(unused) : "memory", "cc");
#endif
    CHECK(next.code == 0xc0000005 && (P)next.address == unused && next.params[1] == unused && next.params[0] == 8);
    next.armed = 0;
    return 0;
}

static __declspec(noinline) U load(volatile U *at) { return *at; }
#ifdef _M_X64
static __declspec(noinline) void deep(U n, void (*f)(void)) {
    volatile char pad[64];
    pad[n % 64] = 1;
    if (n) deep(n - 1, f); else f();
    pad[0] = 2;
}
static U filter(U code, Pointers *p, U want) {
    return code == want && p->record->code == code;
}
static U structured(void) {
    U step = 0;
    volatile U caught = 0, finally = 0;
    __try { load(0); } __except (filter(_exception_code(), _exception_info(), 0xc0000005)) { caught = 1; }
    CHECK(caught == 1);
    __try {
        __try { load((volatile U *)16); } __finally { finally = 1; }
    } __except (1) { caught = 2; }
    CHECK(caught == 2 && finally);
    // The return address of a call to nowhere leads back into this frame.
    __try { ((void (*volatile)(void))0)(); } __except (filter(_exception_code(), _exception_info(), 0xc0000005)) { caught = 3; }
    CHECK(caught == 3);
    void (*volatile nowhere)(void) = 0;
    __try { deep(500, nowhere); } __except (1) { caught = 4; }
    CHECK(caught == 4);
    for (U i = 0; i < 2; ++i) {
        __try { recurse(1); } __except (filter(_exception_code(), _exception_info(), 0xc00000fd)) { caught = 5 + i; }
        CHECK(caught == 5 + i && _resetstkoflw() == 1);
    }
    Context c;
    volatile U returns = 0;
    RtlCaptureContext(&c);
    if (++returns < 3) RtlRestoreContext(&c, 0);
    CHECK(returns == 3);
    return 0;
}
#else
typedef struct Frame { struct Frame *outer; void *handler; } Frame;
static int __cdecl decline(void *r, void *f, void *c, void *d) { (void)r, (void)f, (void)c, (void)d; return 1; }
#endif

void mainCRTStartup(void) {
#ifndef _M_X64
    Frame frame = {0, decline};
    __asm__ volatile("movl %%fs:0, %%eax; movl %%eax, (%0); movl %0, %%fs:0" : : "r"(&frame) : "eax", "memory");
#endif
    U at;
    if (!AddVectoredExceptionHandler(1, vectored)) ExitProcess(1);
    if ((at = faults())) ExitProcess(100 + at);
    if ((at = stack())) ExitProcess(200 + at);
#ifdef _M_X64
    if ((at = structured())) ExitProcess(300 + at);
#endif
    for (P size = 0; size <= 0x40000; size += 0x20000) {
        P thread = CreateThread(0, size, worker, 0, size ? 0x10000 : 0, 0);
        if (!thread || WaitForSingleObject(thread, 20000) || !GetExitCodeThread(thread, &at)) ExitProcess(2);
        if (at) ExitProcess(400 + at);
    }
    // Nobody handles the last one: the process ends with a report. Only the
    // line before tells it from an earlier crash.
    static const char passed[] = "faults passed\n";
    if (!WriteFile(GetStdHandle((U)-11), passed, sizeof passed - 1, &at, 0)) ExitProcess(4);
    load(0);
    ExitProcess(3);
}
