// SPDX-License-Identifier: MIT
// The libraries of another process of the same user, as Process.MainModule
// of .NET asks for them. Exits with 0 or a step number.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
typedef struct { U cb; W *reserved, *desktop, *title; U rest[8]; uint16_t show, extra; void *more; H in, out, err; } Startup;
typedef struct { H process, thread; U pid, tid; } Info;
typedef struct { H base; U size; H entry; } Module;
API W *GetCommandLineW(void);
API H GetModuleHandleW(const W *);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Info *);
API H OpenProcess(U, int, U);
API int TerminateProcess(H, U);
API int CloseHandle(H);
API void Sleep(U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);
API int K32EnumProcessModules(H, H *, U, U *);
API int K32GetModuleInformation(H, H, Module *, U);
API U GetModuleBaseNameA(H, H, char *, U);
API U K32GetModuleBaseNameA(H, H, char *, U);
API U K32GetModuleBaseNameW(H, H, W *, U);
API U K32GetModuleFileNameExW(H, H, W *, U);

static W path[512], other[512], line[600];
static H list[256];
static int look(H process, U own) {
    U need = 0;
    Module mine, theirs;
    if (!K32EnumProcessModules(process, list, sizeof list, &need) || need < 2 * sizeof(H)) return 1;
    if (K32GetModuleFileNameExW(process, list[0], other, 512) != own) return 2;
    for (U i = 0; i <= own; ++i) if (other[i] != path[i]) return 3;
    if (!K32GetModuleInformation(process, list[0], &theirs, sizeof theirs)) return 4;
    if (!K32GetModuleInformation((H)-1, GetModuleHandleW(0), &mine, sizeof mine)) return 5;
    if (theirs.base != list[0] || theirs.size != mine.size || theirs.entry - theirs.base != mine.entry - mine.base) return 6;
    U n = K32GetModuleBaseNameW(process, list[need / sizeof(H) - 1], other, 512);
    if (n < 5 || other[n] || other[n - 4] != '.') return 7; // a library
    H dll = list[need / sizeof(H) - 1];
    char name[512], small[5] = {0, 0, 0, 0, '!'};
    if (GetModuleBaseNameA(process, dll, name, sizeof name) != n || name[n]) return 11;
    for (U i = 0; i < n; ++i) if ((unsigned char)name[i] != other[i]) return 12;
    if (K32GetModuleBaseNameA(process, dll, small, 4) != 3 || small[3] || small[4] != '!') return 13;
    for (U i = 0; i < 3; ++i) if (small[i] != name[i]) return 14;
    if (K32GetModuleBaseNameA(process, dll, name, 0) || GetLastError() != 87) return 15;
    if (K32GetModuleFileNameExW(process, list[0], other, 4) != 4 || other[3] || other[2] != path[2]) return 8;
    if (K32GetModuleFileNameExW(process, 0x123450000, other, 512) || GetLastError() != 6) return 9;
    return 0;
}
void mainCRTStartup(void) {
    const W *c = GetCommandLineW();
    U n = 0;
    while (c[n]) ++n;
    if (n && c[n - 1] == '#') { Sleep(20000); ExitProcess(0); }
    U own = GetModuleFileNameW(0, path, 512), k = 0;
    line[k++] = '"';
    for (U i = 0; i < own; ++i) line[k++] = path[i];
    line[k++] = '"', line[k++] = ' ', line[k++] = '#';
    Startup s = {.cb = sizeof s};
    Info p;
    if (!CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, &s, &p)) ExitProcess(1);
    Sleep(500);
    int step = look(p.process, own);
    if (step) ExitProcess(40 + step);
    H h = OpenProcess(0x410, 0, p.pid);
    step = h ? look(h, own) : 10;
    if (step) ExitProcess(60 + step);
    CloseHandle(h);
    if (!(h = OpenProcess(0x1000, 0, p.pid))) ExitProcess(31);
    U need;
    if (K32EnumProcessModules(h, list, sizeof list, &need) || GetLastError() != 5) ExitProcess(32); // limited rights
    TerminateProcess(p.process, 0);
    ExitProcess(0);
}
