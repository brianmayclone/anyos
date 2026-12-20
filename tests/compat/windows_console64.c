// SPDX-License-Identifier: MIT
// A low preferred address exercises rebasing of the callback pointer.
#include <stdint.h>
typedef int (*Handler)(unsigned);
#define API __declspec(dllimport)
API int SetConsoleCtrlHandler(Handler, int);
API unsigned GetLastError(void);
API unsigned SleepEx(unsigned, int);
API unsigned GetTickCount(void);
API int PathCanonicalizeA(char *, const char *);
API __declspec(noreturn) void ExitProcess(unsigned);
API uint16_t *PathFindExtensionW(const uint16_t *);
API void PathRemoveExtensionW(uint16_t *);
API int PathAppendW(uint16_t *, const uint16_t *);
API int PathRemoveFileSpecW(uint16_t *);
API uint16_t *PathCombineW(uint16_t *, const uint16_t *, const uint16_t *);
API uint16_t *PathFindFileNameW(const uint16_t *);

static int handler(unsigned event) { return event == 0; }
static Handler volatile relocated = handler;

void mainCRTStartup(void) {
    if (relocated != handler || (uintptr_t)relocated < 0x08000000)
        ExitProcess(1);
    if (!SetConsoleCtrlHandler(relocated, 1) || !SetConsoleCtrlHandler(handler, 1) ||
        !SetConsoleCtrlHandler(0, 1) || !SetConsoleCtrlHandler(0, 0) ||
        !SetConsoleCtrlHandler(handler, 0) || !SetConsoleCtrlHandler(handler, 0) ||
        SetConsoleCtrlHandler(handler, 0) || GetLastError() != 87)
        ExitProcess(2);
    uint16_t path[260];
    if (PathCombineW(path, L"C:\\docs", L"sub\\..\\book") != path ||
        PathFindFileNameW(path) != path + 8 || !PathAppendW(path, L"test.pdf") ||
        PathFindFileNameW(path) != path + 13 || !PathRemoveFileSpecW(path) ||
        path[12] || path[11] != 'k')
        ExitProcess(3);
    if (PathFindExtensionW(path) != path + 12 || !PathAppendW(path, L"a.tar.gz") ||
        PathFindExtensionW(path) != path + 18)
        ExitProcess(4);
    PathRemoveExtensionW(path);
    if (path[18] || PathFindExtensionW(path) != path + 14)
        ExitProcess(5);
    static char name[260] = "C:\\test\\..\\book";
    if (!PathCanonicalizeA(name, name) || name[3] != 'b' || name[6] != 'k' || name[7] ||
        PathCanonicalizeA(name, 0) || PathCanonicalizeA(0, name))
        ExitProcess(6);
    static char too_long[261];
    for (unsigned i = 0; i < 260; ++i)
        too_long[i] = 'a';
    if (PathCanonicalizeA(name, too_long))
        ExitProcess(7);
    unsigned start = GetTickCount();
    if (SleepEx(0, 0) || SleepEx(25, 1) || GetTickCount() - start < 24)
        ExitProcess(8);
    ExitProcess(0);
}
