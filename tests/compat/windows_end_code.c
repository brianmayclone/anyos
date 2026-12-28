// SPDX-License-Identifier: MIT
// The end code of a program after exceptions: only one that nobody handled
// decides it. Exit 0, or the number of the case.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ P;
#define API(type) __declspec(dllimport) type __stdcall
API(_Noreturn void) ExitProcess(u32);
API(u16 *) GetCommandLineW(void);
API(u32) GetModuleFileNameW(P, u16 *, u32);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, const void *, P *);
API(u32) WaitForSingleObject(P, u32);
API(int) GetExitCodeProcess(P, u32 *);
API(P) CreateThread(void *, P, u32(__stdcall *)(void *), void *, u32, u32 *);
API(char *) VirtualAlloc(void *, P, u32, u32);
API(int) VirtualProtect(void *, P, u32, u32 *);
API(void *) AddVectoredExceptionHandler(u32, void *);
API(void) RaiseException(u32, u32, u32, const P *);
API(void) Sleep(u32);

static volatile char *closed;
static volatile u32 opened;
// Opens the page and lets the program read it again.
static long __stdcall handler(void **info) {
    u32 old;
    if (*(u32 *)info[0] != 0xc0000005 || !closed) return 0;
    VirtualProtect((void *)closed, 1, 4, &old);
    ++opened;
    return -1;
}
static void handled(void) {
    closed = VirtualAlloc(0, 4096, 0x3000, 1); // PAGE_NOACCESS
    void *mine = AddVectoredExceptionHandler(1, handler);
    if (!closed || !mine || *closed || opened != 1) ExitProcess(99);
    closed = 0;
}
static void fault(void) { *(volatile int *)(P)16 = 1; }
static void divide(void) {
    volatile int zero = 0;
    zero = 5 / zero;
}
static u32 __stdcall second(void *unused) {
    (void)unused;
    fault();
    return 0;
}
static u32 __stdcall survivor(void *unused) {
    (void)unused;
    handled();
    return 0;
}
static _Noreturn void run(u16 mode) {
    switch (mode) {
    case 'a': handled(); ExitProcess(0);
    case 'b': handled(); ExitProcess(7);
    case 'c': fault(); break;
    case 'd': RaiseException(0xe0000042, 0, 0, 0); break;
    case 'e': CreateThread(0, 0, second, 0, 0, 0); Sleep(20000); break;
    case 'f': handled(); divide(); break;
    case 'g': WaitForSingleObject(CreateThread(0, 0, survivor, 0, 0, 0), 20000); ExitProcess(opened == 1 ? 3 : 98);
    }
    ExitProcess(97);
}
void __stdcall start(void) {
    static const u32 codes[] = {0, 7, 0xc0000005, 0xe0000042, 0xc0000005, 0xc0000094, 3};
    u16 *line = GetCommandLineW(), path[300], command[320];
    while (*line) ++line;
    if (line[-2] == '!') run(line[-1]);
    u32 n = GetModuleFileNameW(0, path, 300);
    for (u32 i = 0; i < sizeof codes / sizeof *codes; ++i) {
        u32 at = 0, code = 1234;
        static P info[20]; P made[4]; // STARTUPINFOW, PROCESS_INFORMATION
        info[0] = sizeof(P) == 8 ? 104 : 68;
        command[at++] = '"';
        for (u32 k = 0; k < n; ++k) command[at++] = path[k];
        command[at++] = '"', command[at++] = ' ', command[at++] = '!', command[at++] = (u16)('a' + i), command[at] = 0;
        if (!CreateProcessW(0, command, 0, 0, 0, 0, 0, 0, info, made)) ExitProcess(100);
        if (WaitForSingleObject(made[0], 30000) || !GetExitCodeProcess(made[0], &code) || code != codes[i]) ExitProcess(i + 1);
    }
    ExitProcess(0);
}
