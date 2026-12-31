// SPDX-License-Identifier: MIT
// A program that reads the output of another one to its end may ask for the
// exit code right away. Windows tells it before it closes the last handle.
#define I __declspec(dllimport)
typedef unsigned u32;
typedef __UINTPTR_TYPE__ P;
typedef struct { u32 size; void *inherit; int inheritable; } Security;
typedef struct {
    u32 size; void *reserved, *desktop, *title;
    u32 numbers[8]; unsigned short show, extra; void *more; P in, out, err;
} Startup;
typedef struct { P process, thread; u32 pid, tid; } Made;
I void __stdcall ExitProcess(u32);
I char *__stdcall GetCommandLineA(void);
I u32 __stdcall GetModuleFileNameA(P, char *, u32);
I int __stdcall CreatePipe(P *, P *, Security *, u32);
I int __stdcall SetHandleInformation(P, u32, u32);
I int __stdcall CreateProcessA(const char *, char *, void *, void *, int, u32, void *, const char *, Startup *, Made *);
I int __stdcall ReadFile(P, void *, u32, u32 *, void *);
I int __stdcall WriteFile(P, const void *, u32, u32 *, void *);
I P __stdcall GetStdHandle(u32);
I int __stdcall CloseHandle(P);
I int __stdcall GetExitCodeProcess(P, u32 *);
I u32 __stdcall WaitForSingleObject(P, u32);
enum { CODE = 77, ROUNDS = 40, STILL_ACTIVE = 259 };

void mainCRTStartup(void) {
    static char path[260];
    u32 n = 0, early = 0;
    const char *line = GetCommandLineA();
    while (line[n]) ++n;
    if (n > 5 && line[n - 1] == 'd' && line[n - 2] == 'l' && line[n - 3] == 'i' && line[n - 4] == 'h') {
        WriteFile(GetStdHandle((u32)-11), "x", 1, &n, 0);
        ExitProcess(CODE);
    }
    if (!GetModuleFileNameA(0, path, sizeof path)) ExitProcess(1);
    for (int round = 0; round < ROUNDS; ++round) {
        P in, out;
        Security share = {sizeof share, 0, 1};
        Startup start = {.size = sizeof start, .numbers = {[7] = 0x100}};
        Made made;
        char command[] = "x child", byte;
        u32 got = 0, code = 0, total = 0;
        if (!CreatePipe(&in, &out, &share, 0) || !SetHandleInformation(in, 1, 0)) ExitProcess(2);
        start.out = start.err = out;
        if (!CreateProcessA(path, command, 0, 0, 1, 0, 0, 0, &start, &made)) ExitProcess(3);
        CloseHandle(out);
        while (ReadFile(in, &byte, 1, &got, 0) && got) total += got;
        if (!GetExitCodeProcess(made.process, &code)) ExitProcess(4);
        if (code == STILL_ACTIVE) ++early;
        else if (code != CODE) ExitProcess(5);
        if (total != 1) ExitProcess(6);
        if (WaitForSingleObject(made.process, 10000)) ExitProcess(7);
        if (!GetExitCodeProcess(made.process, &code) || code != CODE) ExitProcess(8);
        CloseHandle(made.process);
        CloseHandle(made.thread);
        CloseHandle(in);
    }
    ExitProcess(early ? 100 + early : 0);
}
