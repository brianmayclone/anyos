// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetProcessHeap(void);
API U InterlockedIncrement(volatile U *);
API U InterlockedDecrement(volatile U *);
API U InterlockedExchange(volatile U *, U);
API U HeapCreate(U, U, U);
API int HeapDestroy(U);
API void *HeapAlloc(U, U, U);
API int HeapFree(U, U, void *);
API void *HeapReAlloc(U, U, void *, U);
API U HeapSize(U, U, void *);
API int HeapSetInformation(U, U, const U *, U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    U heap = GetProcessHeap(), mode = 2;
    if (!heap || !HeapSetInformation(heap, 0, &mode, sizeof mode))
        ExitProcess(1);
    if (HeapSetInformation(heap, 0, &mode, 1) || GetLastError() != 87)
        ExitProcess(2);
    if (HeapSetInformation(0, 1, 0, 0) || GetLastError() != 50)
        ExitProcess(3);
    if (HeapSetInformation(UINT32_MAX, 0, &mode, sizeof mode) || GetLastError() != 6)
        ExitProcess(4);
    if (HeapSetInformation(heap, 9, 0, 0) || GetLastError() != 87)
        ExitProcess(5);
    U first = HeapCreate(0, 4096, 0), second = HeapCreate(1, 0, 4096);
    if (!first || !second || first == second || HeapDestroy(heap))
        ExitProcess(6);
    uint8_t *p = HeapAlloc(first, 8, 24);
    if (!p || p[0] || HeapSize(first, 0, p) != 24 || HeapSize(heap, 0, p) != UINT32_MAX)
        ExitProcess(7);
    p[0] = 77;
    if (HeapFree(second, 0, p))
        ExitProcess(81);
    if (HeapFree(heap, 0, p))
        ExitProcess(82);
    if (HeapReAlloc(second, 0, p, 16))
        ExitProcess(8);
    p = HeapReAlloc(first, 8, p, 8192);
    if (!p || p[0] != 77 || p[8191] || HeapSize(first, 0, p) != 8192)
        ExitProcess(9);
    if (!HeapFree(first, 0, p) || HeapFree(first, 0, p))
        ExitProcess(10);
    p = HeapAlloc(second, 0, 4096);
    if (!p || HeapAlloc(second, 0, 1) || HeapReAlloc(second, 0, p, 4097) ||
        HeapSize(second, 0, p) != 4096)
        ExitProcess(11);
    if (!HeapDestroy(second) || HeapFree(second, 0, p) || !HeapDestroy(first))
        ExitProcess(12);
    volatile U count = UINT32_MAX;
    if (InterlockedIncrement(&count) != 0 || count ||
        InterlockedDecrement(&count) != UINT32_MAX || count != UINT32_MAX ||
        InterlockedExchange(&count, 123) != UINT32_MAX || count != 123)
        ExitProcess(13);
    ExitProcess(0);
}
