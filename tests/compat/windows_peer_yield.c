// SPDX-License-Identifier: MIT
// Two above-normal workers share one CPU with their normal-priority
// coordinator. Their explicit yields must let it run and release them.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
API H CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
API H SetThreadAffinityMask(H, H);
API int SetThreadPriority(H, int);
API int GetThreadPriority(H);
API U GetTickCount(void);
API int SwitchToThread(void);
API void Sleep(U);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API int CloseHandle(H);
API __declspec(noreturn) void ExitProcess(U);

static U ready, start, done;
static U __stdcall worker(void *arg) {
    (void)arg;
    if (!SetThreadAffinityMask((H)-2, 1) || !SetThreadPriority((H)-2, 1))
        return 1;
    __atomic_add_fetch(&ready, 1, __ATOMIC_RELEASE);
    while (!__atomic_load_n(&start, __ATOMIC_ACQUIRE)) Sleep(1);
    U before = GetTickCount();
    do {
        SwitchToThread();
        if (GetThreadPriority((H)-2) != 1) return 2;
        if (GetTickCount() - before > 500) return 3;
    } while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE));
    return 0;
}

void mainCRTStartup(void) {
    if (!SetThreadAffinityMask((H)-2, 1)) ExitProcess(1);
    H threads[2];
    for (U i = 0; i < 2; ++i)
        if (!(threads[i] = CreateThread(0, 0, worker, 0, 0, 0))) ExitProcess(2);
    U before = GetTickCount();
    while (__atomic_load_n(&ready, __ATOMIC_ACQUIRE) != 2) {
        if (GetTickCount() - before > 2000) ExitProcess(3);
        Sleep(1);
    }
    __atomic_store_n(&start, 1, __ATOMIC_RELEASE);
    Sleep(20);
    __atomic_store_n(&done, 1, __ATOMIC_RELEASE);
    for (U i = 0; i < 2; ++i) {
        U code;
        if (WaitForSingleObject(threads[i], 1000) || !GetExitCodeThread(threads[i], &code) ||
            !CloseHandle(threads[i])) ExitProcess(4);
        if (code) ExitProcess(10 + code);
    }
    ExitProcess(0);
}
