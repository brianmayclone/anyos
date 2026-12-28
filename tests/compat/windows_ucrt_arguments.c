// SPDX-License-Identifier: MIT
// The startup code of the Universal CRT asks for the arguments that the
// loader has prepared. Starts itself with some. Exits with 0 or a step number.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport)
typedef struct { U cb; W *reserved, *desktop, *title; U rest[8]; uint16_t show, extra; void *more; H in, out, err; } Startup;
typedef struct { H process, thread; U pid, tid; } Info;
API char *GetCommandLineA(void);
API char **__p__acmdln(void);
API int _configure_narrow_argv(int);
API int _configure_wide_argv(int);
API int *__p___argc(void);
API char ***__p___argv(void);
API W ***__p___wargv(void);
API U GetModuleFileNameW(H, W *, U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Info *);
API U WaitForSingleObject(H, U);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);
static W path[512], line[600];
static int same(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}

static int startup(void) {
    char **slot = __p__acmdln();
    const char *raw = GetCommandLineA();
    if (!slot || !*slot || !raw || !*raw || !same(*slot, raw)) return 11;
    char *saved = *slot;
    char other[] = "replacement";
    *slot = other;
    if (__p__acmdln() != slot || *slot != other || GetCommandLineA() != raw) return 12;
    *slot = 0;
    if (__p__acmdln() != slot || *slot) return 15;
    *slot = saved;
    return 0;
}

static int child(void) {
    const char *raw = *__p__acmdln();
    while (*raw && !same(raw, " one \"t o\"")) ++raw;
    if (!*raw || raw == *__p__acmdln() || **__p__acmdln() != '"' || raw[-1] != '"') return 24;
    char **a = *__p___argv();
    W **w = *__p___wargv();
    if (*__p___argc() != 3) return 21;
    if (!a[0] || !a[1] || a[1][0] != 'o' || a[1][3] || a[2][1] != ' ' || a[2][3] || a[3]) return 22;
    if (!w[0] || !w[1] || w[1][0] != 'o' || w[1][3] || w[2][1] != ' ' || w[2][3] || w[3]) return 23;
    return 0;
}
void mainCRTStartup(void) {
    int result = startup();
    if (result) ExitProcess((U)result);
    if (_configure_narrow_argv(1) || _configure_wide_argv(1)) ExitProcess(1);
    if (*__p___argc() < 1 || !(*__p___argv())[0] || !(*__p___wargv())[0]) ExitProcess(2);
    if (*__p___argc() > 1) ExitProcess((U)child());
    U n = GetModuleFileNameW(0, path, 512), k = 0, code = 99;
    line[k++] = '"';
    for (U i = 0; i < n; ++i) line[k++] = path[i];
    for (const char *p = "\" one \"t o\""; *p; ++p) line[k++] = (W)*p;
    Startup s = {.cb = sizeof s};
    Info p;
    if (!CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, &s, &p)) ExitProcess(3);
    if (WaitForSingleObject(p.process, 10000) || !GetExitCodeProcess(p.process, &code)) ExitProcess(4);
    ExitProcess(code);
}
