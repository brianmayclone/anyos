// SPDX-License-Identifier: MIT
// A process handle is shared by the creating process's threads only.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API H CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API U GetModuleFileNameW(H, W *, U);
API const W *GetCommandLineW(void);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API U WaitForSingleObject(H, U);
API int CloseHandle(H);
API H CreateEventW(void *, int, int, const W *);
API H OpenEventW(U, int, const W *);
API int SetEvent(H);
API U GetLastError(void);
API int GetExitCodeProcess(H, U *);
API __declspec(noreturn) void ExitProcess(U);

static W path[260];
static const W name[] = L"Local\\WxeWorkerChildBarrier";
static H process[4];
static U status;
static int spawn(W *line, H *info) {
    static H startup[17] = {0};
    startup[0] = sizeof(H) == 4 ? 68 : 104;
    return CreateProcessW(path, line, NULL, NULL, 0, 0, NULL, NULL, startup, info);
}
static U __stdcall start_child(void *arg) {
    (void)arg;
    W line[] = L"probe.exe #wait";
    return spawn(line, process) ? 0 : 1;
}
static U __stdcall wait_child(void *arg) {
    (void)arg;
    if (WaitForSingleObject(process[0], 5000) || !GetExitCodeProcess(process[0], &status))
        status = 0;
    return 0;
}
static void worker(U (__stdcall *fn)(void *)) {
    U id;
    H th = CreateThread(NULL, 0, fn, NULL, 0, &id);
    if (!th || WaitForSingleObject(th, 10000) || !CloseHandle(th)) ExitProcess(1);
}
void mainCRTStartup(void) {
    for (const W *p = GetCommandLineW(); *p; ++p) {
        if (*p != ' ' || p[1] != '#') continue;
        if (p[2] == 'w') {
            H ev = OpenEventW(0x100000, 0, name);
            if (!ev || WaitForSingleObject(ev, 10000) || !CloseHandle(ev)) ExitProcess(2);
            ExitProcess(43);
        }
        // No process handles were inherited from the parent.
        H foreign = 0;
        for (const W *q = p + 2; *q; ++q) foreign = (foreign << 4) | (*q - 'A');
        if (GetExitCodeProcess(foreign, &status) || GetLastError() != 6) ExitProcess(3);
        ExitProcess(44);
    }
    H ev = CreateEventW(NULL, 1, 0, name);
    if (!ev || !GetModuleFileNameW(0, path, 260)) ExitProcess(4);
    worker(start_child);
    if (!process[0] || !GetExitCodeProcess(process[0], &status) || status != 259)
        ExitProcess(5);
    W line[] = L"probe.exe #AAAAAAAAAAAAAAAA";
    for (unsigned i = 0; i < sizeof(H) * 2; ++i)
        line[26-i] += (process[0] >> (4*i)) & 15;
    H sibling[4];
    if (!spawn(line, sibling) || WaitForSingleObject(sibling[0], 5000) ||
        !GetExitCodeProcess(sibling[0], &status) || status != 44 ||
        !CloseHandle(sibling[0]) || !CloseHandle(sibling[1])) ExitProcess(6);
    if (!SetEvent(ev)) ExitProcess(7);
    worker(wait_child);
    if (status != 43 || !GetExitCodeProcess(process[0], &status) || status != 43 ||
        !CloseHandle(process[0]) || !CloseHandle(process[1]) || !CloseHandle(ev)) ExitProcess(8);
    ExitProcess(0);
}
