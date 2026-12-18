// SPDX-License-Identifier: MIT
// Start this program as worker.exe in a WXE working directory.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API void Sleep(U);
API U CreateEventW(void *, int, int, const uint16_t *);
API U CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
API const uint16_t *GetCommandLineW(void);
API int CreateProcessW(const uint16_t *, uint16_t *, void *, void *, int, U, void *, const uint16_t *, U *, U *);
API U WaitForSingleObject(U, U);
API int GetExitCodeProcess(U, U *);
API int CloseHandle(U);
API __declspec(noreturn) void ExitProcess(U);

static U __stdcall worker(void *arg) {
    Sleep(50);
    if (arg) ExitProcess(37);
    return 17; // Ordinary thread completion must leave the leader alive.
}

void mainCRTStartup(void) {
    for (const uint16_t *p = GetCommandLineW(); *p; ++p) {
        if (*p != ' ' || p[1] != 'c' || p[2]) continue;
        U event = CreateEventW(0, 1, 0, 0);
        if (!event || !CreateThread(0, 0, worker, &event, 0, 0)) ExitProcess(41);
        WaitForSingleObject(event, 1500);
        ExitProcess(42); // A process exit must interrupt this blocked leader.
    }
    U thread = CreateThread(0, 0, worker, 0, 0, 0);
    if (!thread || WaitForSingleObject(thread, 3000) || !CloseHandle(thread)) ExitProcess(1);

    static uint16_t line[] = L"worker.exe c";
    static U startup[17] = {68}, child[4];
    if (!CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, startup, child)) ExitProcess(2);
    U status;
    if (WaitForSingleObject(child[0], 5000)) ExitProcess(3);
    if (!GetExitCodeProcess(child[0], &status) || status != 37) ExitProcess(4);
    if (!CloseHandle(child[1]) || !CloseHandle(child[0])) ExitProcess(5);
    ExitProcess(0);
}
