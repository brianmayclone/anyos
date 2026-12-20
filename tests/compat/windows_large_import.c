// SPDX-License-Identifier: MIT
#include <stdint.h>
#ifdef FIXTURE
// Touch both ends through an absolute pointer requiring a DIR64 relocation.
static volatile unsigned char data[(8 << 20) + 1] = { [0] = 15, [8 << 20] = 27 };
static volatile unsigned char *volatile relocated = data;
__declspec(dllexport) unsigned large_probe(void) {
    unsigned result = relocated[0] + relocated[8 << 20];
    relocated[0]++;
    return result;
}
#else
#define API __declspec(dllimport) __stdcall
typedef uintptr_t H;
typedef uint16_t W;
API unsigned large_probe(void);
API __declspec(noreturn) void ExitProcess(unsigned);
API const W *GetCommandLineW(void);
API unsigned GetModuleFileNameW(H, W *, unsigned);
API int CreateProcessW(W *, W *, void *, void *, int, unsigned, void *, void *, void *, void *);
API unsigned WaitForSingleObject(H, unsigned);
API int GetExitCodeProcess(H, unsigned *);
API int CloseHandle(H);

void mainCRTStartup(void) {
    if (large_probe() != 42) ExitProcess(1);
    for (const W *p = GetCommandLineW(); *p; ++p)
        if (*p == '@') ExitProcess(42);
    static W path[512], line[] = L"large.exe @";
    unsigned n = GetModuleFileNameW(0, path, 512);
    if (!n || n >= 512) ExitProcess(2);
    static H startup[13];
    startup[0] = sizeof startup;
    H child[3];
    for (unsigned i = 0; i < 3; ++i) {
        unsigned status;
        if (!CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, child)) ExitProcess(3);
        if (WaitForSingleObject(child[0], 15000) || !GetExitCodeProcess(child[0], &status) ||
            status != 42 || !CloseHandle(child[0]) || !CloseHandle(child[1]))
            ExitProcess(4);
    }
    ExitProcess(large_probe() == 43 ? 0 : 5);
}
#endif
