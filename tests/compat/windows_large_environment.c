// SPDX-License-Identifier: MIT
// Children get many and long variables, inherited or from a block of the
// caller, in the Win32 functions and in the vectors of the C runtime.
// Exits with 0 or a step number.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { U cb; W *reserved, *desktop, *title; U rest[8]; uint16_t show, extra; void *more; H in, out, err; } Startup;
typedef struct { H process, thread; U pid, tid; } Info;
API const W *STD GetCommandLineW(void);
API W *STD GetEnvironmentStringsW(void);
API int STD FreeEnvironmentStringsW(W *);
API U STD GetEnvironmentVariableW(const W *, W *, U);
API int STD SetEnvironmentVariableW(const W *, const W *);
API U STD GetModuleFileNameW(H, W *, U);
API int STD CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Info *);
API U STD WaitForSingleObject(H, U);
API int STD GetExitCodeProcess(H, U *);
API __declspec(noreturn) void STD ExitProcess(U);
API int __cdecl _initialize_narrow_environment(void);
API int __cdecl _initialize_wide_environment(void);
API char ***__cdecl __p__environ(void);
API W ***__cdecl __p__wenviron(void);

enum { COUNT = 300, LONG = 32000 };
static W path[512], line[600], big[LONG + 1], got[LONG + 8], block[60000];
static W *name_of(int i) {
    static W name[8] = {'V', 'A', 'R'};
    name[3] = (W)('0' + i / 100), name[4] = (W)('0' + i / 10 % 10), name[5] = (W)('0' + i % 10);
    return name;
}
static int look(void) {
    for (int i = 0; i < COUNT; ++i)
        if (GetEnvironmentVariableW(name_of(i), got, 8) != 1 || got[0] != 'a' + i % 26) return 1;
    if (GetEnvironmentVariableW(L"BIG", got, LONG + 8) != LONG || got[LONG] || got[LONG - 1] != 'z') return 2;
    W *all = GetEnvironmentStringsW();
    U seen = 0, longest = 0;
    if (!all) return 3;
    for (W *p = all; *p; ++seen) {
        U n = 0;
        while (p[n]) ++n;
        if (n > longest) longest = n;
        p += n + 1;
    }
    FreeEnvironmentStringsW(all);
    if (seen < COUNT + 1 || longest != LONG + 4) return 4;
    if (_initialize_narrow_environment() || _initialize_wide_environment()) return 5;
    char **a = *__p__environ();
    W **w = *__p__wenviron();
    U narrow = 0, wide = 0, na = 0, nw = 0;
    for (; a[na]; ++na) narrow += a[na][0] == 'V' && a[na][1] == 'A' && a[na][2] == 'R' && a[na][6] == '=';
    for (; w[nw]; ++nw) wide += w[nw][0] == 'V' && w[nw][1] == 'A' && w[nw][2] == 'R' && w[nw][6] == '=';
    return narrow != COUNT || wide != COUNT ? 6 : na != nw ? 7 : 0;
}
static U start(void *environment) {
    Startup s = {.cb = sizeof s};
    Info p;
    U code = 99;
    if (!CreateProcessW(0, line, 0, 0, 0, environment ? 0x400 : 0, environment, 0, &s, &p)) return 98;
    if (WaitForSingleObject(p.process, 20000) || !GetExitCodeProcess(p.process, &code)) return 97;
    return code;
}
void __cdecl mainCRTStartup(void) {
    const W *c = GetCommandLineW();
    U n = 0, k = 0;
    while (c[n]) ++n;
    if (n && c[n - 1] == '#') ExitProcess((U)look());
    for (int i = 0; i < LONG; ++i) big[i] = 'z';
    if (!SetEnvironmentVariableW(L"BIG", big)) ExitProcess(10);
    for (int i = 0; i < COUNT; ++i) {
        W value[2] = {(W)('a' + i % 26)};
        if (!SetEnvironmentVariableW(name_of(i), value)) ExitProcess(11);
    }
    n = GetModuleFileNameW(0, path, 512);
    line[k++] = '"';
    for (U i = 0; i < n; ++i) line[k++] = path[i];
    line[k++] = '"', line[k++] = ' ', line[k++] = '#';
    U code = start(0);
    if (code) ExitProcess(100 + code);
    W *all = GetEnvironmentStringsW();
    if (!all) ExitProcess(12);
    for (k = 0; all[k] || all[k + 1]; ++k) {
        if (k + 3 > sizeof block / 2) ExitProcess(13);
        block[k] = all[k];
    }
    code = start(block);
    ExitProcess(code ? 200 + code : 0);
}
void *__cdecl memset(void *d, int c, size_t n) {
    for (volatile char *p = d; n--;) *p++ = (char)c;
    return d;
}
