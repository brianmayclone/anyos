// SPDX-License-Identifier: MIT
// Compare VirtualQuery against the actual thread's NT_TIB boundaries.
#include <stdint.h>
typedef uintptr_t P;
typedef uint32_t U;
typedef struct { P base, allocation; U initial; P size; U state, protection, kind; } Info;
#define API __declspec(dllimport) __stdcall
API P VirtualQuery(const void *, Info *, P);
API void GetCurrentThreadStackLimits(P *, P *);
API P CreateThread(void *, P, U (__stdcall *)(void *), void *, U, U *);
API U ResumeThread(P);
API void SetLastError(U);
API U GetLastError(void);
API U WaitForSingleObject(P, U);
API int GetExitCodeThread(P, U *);
API int CloseHandle(P);
API __declspec(noreturn) void ExitProcess(U);

#ifdef _M_X64
API U TlsAlloc(void);
API int TlsSetValue(U, void *);
API void *TlsGetValue(U);
API int TlsFree(U);
static U index;
static void *direct_value(void) {
    P teb;
    __asm__ volatile ("movq %%gs:48, %0" : "=r"(teb));
    return ((void *volatile *)(teb + 0x1480))[index];
}
#endif

static U __stdcall inspect(void *parent) {
    Info info;
    P low, top;
#ifdef _M_IX86
    __asm__ volatile ("movl %%fs:8, %0; movl %%fs:4, %1" : "=r"(low), "=r"(top));
#else
    __asm__ volatile ("movq %%gs:16, %0; movq %%gs:8, %1" : "=r"(low), "=r"(top));
#endif
    if (!low || low >= (P)&info || top <= (P)&info) return 1;
    P reported_low = 0, reported_top = 0;
    GetCurrentThreadStackLimits(&reported_low, &reported_top);
    // NT_TIB.StackLimit is the committed end. A guard page and the reserve
    // for overflow handlers follow down to the end of the allocation.
    P limit = low;
    low = reported_low;
    if (low >= limit || limit - low > 0x10000 || reported_top != top) return 17;
    // The requested 0x30001 reservation rounds up to 64 KiB granularity.
    // Dropping the reservation flag would instead allocate a 1 MiB stack.
    if (parent && top - low != 0x40000) return 9;
    if (VirtualQuery(&info, &info, sizeof info) != sizeof info ||
        info.base != ((P)&info & ~(P)4095) || info.allocation != low ||
        info.size != top - info.base || info.initial != 4 ||
        info.protection != 4 || info.kind != 0x20000 || info.state != 0x1000)
        return 2;
    if (!VirtualQuery((void *)low, &info, sizeof info) || info.size != limit - 4096 - low ||
        !VirtualQuery((void *)(limit - 4096), &info, sizeof info) || info.size != 4096 ||
        info.allocation != low || info.protection != 0x104)
        return 3;
    if (VirtualQuery((void *)(low - 1), &info, sizeof info) && info.allocation == low)
        return 4;
    if (VirtualQuery((void *)top, &info, sizeof info) && info.allocation == low)
        return 5;
    if (parent && (!VirtualQuery(parent, &info, sizeof info) || !info.allocation ||
                   info.allocation == low || info.state != 0x1000)) return 6;
#ifdef _M_X64
    if (parent) {
        if (direct_value() || TlsGetValue(index) || !TlsSetValue(index, &info) ||
            direct_value() != &info || TlsGetValue(index) != &info) return 7;
        if (!TlsFree(index) || direct_value()) return 8;
    }
#endif
    return 0;
}

void mainCRTStartup(void) {
    U status = inspect(0);
    if (status) ExitProcess(status);
    const U sentinel = 0x12345678;
    U tid = sentinel;
    SetLastError(4242);
    if (CreateThread(0, 0, inspect, 0, 1, &tid) ||
        GetLastError() != 87 || tid != sentinel)
        ExitProcess(13);
    SetLastError(4242);
    if (CreateThread(0, 0, 0, 0, 0, &tid) ||
        GetLastError() != 87 || tid != sentinel)
        ExitProcess(14);
    // WXE currently limits the eagerly mapped worker stack to 32 MiB.
    SetLastError(4242);
    if (CreateThread(0, (32u << 20) + 1, inspect, 0, 0x10000, &tid) ||
        GetLastError() != 8 || tid != sentinel)
        ExitProcess(15);
#ifdef _M_X64
    index = TlsAlloc();
    if (index >= 64 || direct_value() || !TlsSetValue(index, &status) ||
        direct_value() != &status || TlsGetValue(index) != &status) ExitProcess(11);
#endif
    tid = 0;
    P thread = CreateThread(0, 0x30001, inspect, &status, 0x10004, &tid);
    if (!thread || !tid || WaitForSingleObject(thread, 0) != 258 || ResumeThread(thread) != 1)
        ExitProcess(16);
    if (WaitForSingleObject(thread, 10000) || !GetExitCodeThread(thread, &status) ||
        !CloseHandle(thread)) ExitProcess(10);
#ifdef _M_X64
    if (!status && (direct_value() || TlsAlloc() != index || direct_value() ||
                    TlsGetValue(index) || !TlsFree(index))) ExitProcess(12);
#endif
    ExitProcess(status ? 20 + status : 0);
}
