// SPDX-License-Identifier: MIT
// Registers of a suspended PE32+ thread: one that computes, one that waits in
// a call, the vector registers, and a change of all of them. Exits with 0 or
// a step number.
#include <stdint.h>
typedef uint32_t U;
typedef void *H;
typedef struct {
    uint64_t home[6];
    U flags, mxcsr;
    uint16_t seg[6];
    U eflags;
    uint64_t debug[6], rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8, r9, r10, r11, r12, r13, r14, r15, rip;
    uint8_t fx[512], rest[464];
} __attribute__((aligned(16))) Context;
_Static_assert(sizeof(Context) == 1232, "CONTEXT");
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U);
API H CreateThread(void *, uint64_t, U (*)(void *), void *, U, U *);
API H OpenThread(U, int, U);
API U SuspendThread(H);
API U ResumeThread(H);
API int GetThreadContext(H, Context *);
API int SetThreadContext(H, const Context *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);
API int SetEvent(H);
API H CreateEventW(void *, int, int, const void *);
API U GetLastError(void);
API void Sleep(U);

void *memset(void *p, int v, uint64_t n) {
    volatile uint8_t *b = p;
    while (n--) *b++ = (uint8_t)v;
    return p;
}
enum { FULL = 0x10000b, ALL = 0x10001f, REQUEST = 0x40000000, SERVICE = 0x10000000 };
static volatile int spinning;
static H event;
extern char spin_begin[], spin_end[];
// Every register that the caller has to keep gets a value of its own.
U spin(void *);
U landed(void *);
__asm__(".text\n.globl spin\nspin:\n push rbx\n push rsi\n push rdi\n push r12\n push r13\n push r14\n push r15\n sub rsp, 32\n"
        " mov rbx, 0x1111222233334444\n mov rsi, 0x2222333344445555\n mov rdi, 0x3333444455556666\n"
        " mov r8, 0x8888\n mov r9, 0x9999\n mov r10, 0xaaaa\n mov r11, 0xbbbb\n"
        " mov r12, 0xcccc\n mov r13, 0xdddd\n mov r14, 0xeeee\n mov r15, 0x7777888899990000\n"
        " movq xmm6, rbx\n movq xmm15, r15\n mov dword ptr [rip + spinning], 1\n"
        ".globl spin_begin\nspin_begin:\n pause\n jmp spin_begin\n.globl spin_end\nspin_end:\n"
        // Reached by SetThreadContext only: the sum of what it has set
        ".globl landed\nlanded:\n movq rax, xmm6\n add rax, rbx\n add rax, r15\n add rax, r8\n add rax, rcx\n"
        " add rsp, 32\n pop r15\n pop r14\n pop r13\n pop r12\n pop rdi\n pop rsi\n pop rbx\n ret\n");
static U wait(void *unused) {
    (void)unused;
    return WaitForSingleObject(event, 60000) + 40;
}

void mainCRTStartup(void) {
    static Context c, d;
    U id = 0, code = 0;
    event = CreateEventW(0, 1, 0, 0);
    H t = CreateThread(0, 0, spin, 0, 0, &id);
    if (!t || !event) ExitProcess(1);
    while (!spinning) Sleep(1);
    for (int i = 0; i < 200; ++i) {
        if (SuspendThread(t)) ExitProcess(2);
        c = (Context){.flags = ALL | REQUEST};
        if (!GetThreadContext(t, &c)) ExitProcess(3);
        if (c.rip < (uint64_t)spin_begin || c.rip >= (uint64_t)spin_end) ExitProcess(4);
        if (c.flags & SERVICE || !(c.flags & 0x80000000u)) ExitProcess(5);
        if (c.rbx != 0x1111222233334444 || c.rsi != 0x2222333344445555 || c.rdi != 0x3333444455556666) ExitProcess(6);
        if (c.r8 != 0x8888 || c.r9 != 0x9999 || c.r10 != 0xaaaa || c.r11 != 0xbbbb || c.r12 != 0xcccc ||
            c.r13 != 0xdddd || c.r14 != 0xeeee || c.r15 != 0x7777888899990000) ExitProcess(7);
        if (*(uint64_t *)(c.fx + 160 + 96) != c.rbx || *(uint64_t *)(c.fx + 160 + 240) != c.r15) ExitProcess(8);
        if (c.mxcsr != 0x1f80 || c.seg[0] != 0x33 || c.debug[5]) ExitProcess(9);
        if (ResumeThread(t) != 1) ExitProcess(10);
    }
    // A handle without the right, and flags of another processor
    H weak = OpenThread(0x0002, 0, id);
    if (!weak || GetThreadContext(weak, &c) || GetLastError() != 5) ExitProcess(11);
    H reader = OpenThread(0x0008, 0, id);
    if (!reader || SetThreadContext(reader, &c) || GetLastError() != 5) ExitProcess(12);
    c.flags = 0x10007;
    if (GetThreadContext(t, &c) || GetLastError() != 87) ExitProcess(13);

    if (SuspendThread(t)) ExitProcess(14);
    c = (Context){.flags = FULL};
    if (!GetThreadContext(reader, &c)) ExitProcess(15);
    c.rip = (uint64_t)landed;
    c.rbx = 1000, c.r15 = 200, c.r8 = 30, c.rcx = 4;
    *(uint64_t *)(c.fx + 160 + 96) = 50000;
    if (!SetThreadContext(t, &c)) ExitProcess(16);
    d = (Context){.flags = FULL};
    if (!GetThreadContext(t, &d) || d.rip != c.rip || d.rbx != 1000 || d.rsp != c.rsp) ExitProcess(17);
    if (ResumeThread(t) != 1 || WaitForSingleObject(t, 10000)) ExitProcess(18);
    if (!GetExitCodeThread(t, &code) || code != 51234) ExitProcess(19);

    t = CreateThread(0, 0, wait, 0, 0, 0);
    Sleep(200);
    if (!t || SuspendThread(t)) ExitProcess(20);
    c = (Context){.flags = FULL | REQUEST};
    if (!GetThreadContext(t, &c) || !(c.flags & SERVICE) || !c.rip || !c.rsp) ExitProcess(21);
    SetEvent(event);
    Sleep(100);
    if (WaitForSingleObject(t, 100) != 258) ExitProcess(22);
    c = (Context){.flags = FULL};
    if (!GetThreadContext(t, &c)) ExitProcess(23); // now at the end of its call
    if (ResumeThread(t) != 1 || WaitForSingleObject(t, 10000)) ExitProcess(24);
    if (!GetExitCodeThread(t, &code) || code != 40) ExitProcess(25);
    CloseHandle(t);
    ExitProcess(0);
}
