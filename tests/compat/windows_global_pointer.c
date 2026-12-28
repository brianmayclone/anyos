// SPDX-License-Identifier: MIT
// The functions for global memory also take a pointer to fixed memory.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t u32; typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(u32);
API H __stdcall GetProcessHeap(void);
API void *__stdcall HeapAlloc(H, u32, size_t);
API void *__stdcall GlobalAlloc(u32, size_t);
API void *__stdcall GlobalLock(void *);
API int __stdcall GlobalUnlock(void *);
API size_t __stdcall GlobalSize(void *);
API u32 __stdcall GlobalFlags(void *);
API void *__stdcall GlobalFree(void *);
API u32 __stdcall GetLastError(void);
API void __stdcall SetLastError(u32);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
void start(void) {
    char *p = HeapAlloc(GetProcessHeap(), 8, 100);
    CHECK(p && GlobalLock(p) == p && GlobalUnlock(p) && GlobalSize(p) == 100 && GlobalFlags(p) == 0);
    CHECK(!GlobalFree(p));
    p = GlobalAlloc(0, 50);
    CHECK(p && GlobalLock(p) == p && GlobalUnlock(p) && GlobalSize(p) == 50 && !GlobalFree(p));
    void *h = GlobalAlloc(2, 30);
    CHECK(h && (p = GlobalLock(h)) && p != h && GlobalSize(h) == 30 && GlobalFlags(h) == 1);
    CHECK(!GlobalUnlock(h) && !GlobalFree(h));
    // Neither an old handle nor an address without memory.
    SetLastError(0);
    CHECK(!GlobalLock(h) && GetLastError() == 6);
    SetLastError(0);
    CHECK(!GlobalLock((void *)(H)0x20000) && GetLastError() == 6 && !GlobalLock(NULL));
    CHECK(GlobalFlags((void *)(H)0x20000) == 0x8000 && GlobalFree((void *)(H)0x20000));
    ExitProcess(0);
}
