// SPDX-License-Identifier: MIT
// Compare VirtualQuery against the actual thread's NT_TIB boundaries.
#include <stdint.h>
typedef uintptr_t P;
typedef uint32_t U;
typedef struct { P base, allocation; U initial; P size; U state, protection, kind; } Info;
#define API __declspec(dllimport) __stdcall
API P VirtualQuery(const void *, Info *, P);
API P CreateThread(void *, P, U (__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(P, U);
API int GetExitCodeThread(P, U *);
API int CloseHandle(P);
API __declspec(noreturn) void ExitProcess(U);

static U __stdcall inspect(void *parent) {
    Info info;
    P low, top;
#ifdef _M_IX86
    __asm__ volatile ("movl %%fs:8, %0; movl %%fs:4, %1" : "=r"(low), "=r"(top));
#else
    __asm__ volatile ("movq %%gs:16, %0; movq %%gs:8, %1" : "=r"(low), "=r"(top));
#endif
    if (!low || low >= (P)&info || top <= (P)&info) return 1;
    if (VirtualQuery(&info, &info, sizeof info) != sizeof info ||
        info.base != ((P)&info & ~(P)4095) || info.allocation != low ||
        info.size != top - info.base || info.initial != 4 ||
        info.protection != 4 || info.kind != 0x20000 || info.state != 0x1000)
        return 2;
    if (!VirtualQuery((void *)low, &info, sizeof info) || info.size != top - low)
        return 3;
    if (VirtualQuery((void *)(low - 1), &info, sizeof info) && info.allocation == low)
        return 4;
    if (VirtualQuery((void *)top, &info, sizeof info) && info.allocation == low)
        return 5;
    if (parent && (!VirtualQuery(parent, &info, sizeof info) || !info.allocation ||
                   info.allocation == low || info.state != 0x1000)) return 6;
    return 0;
}

void mainCRTStartup(void) {
    U status = inspect(0);
    if (status) ExitProcess(status);
    P thread = CreateThread(0, 0x40000, inspect, &status, 0x10000, 0);
    if (!thread || WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &status) ||
        !CloseHandle(thread)) ExitProcess(10);
    ExitProcess(status ? 20 + status : 0);
}
