// SPDX-License-Identifier: MIT
// Force a Win64 generated profile DLL away from its preferred base.
#include <stdint.h>
#include <stddef.h>
typedef uintptr_t H;
typedef uint32_t U;
#define API __declspec(dllimport)
API void ExitProcess(U);
API H CreateFileW(const uint16_t *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);
API H VirtualAlloc(H, H, U, U);
API int VirtualFree(H, H, U);
API H LoadLibraryA(const char *);
API H GetProcAddress(H, const char *);

void mainCRTStartup(void) {
    H file = CreateFileW(L"C:\\Windows\\System32\\api-ms-win-crt-string-l1-1-0.dll",
                         0x80000000, 1, NULL, 3, 0, 0);
    uint8_t bytes[512];
    U n, pe;
    H base;
    if (file == UINTPTR_MAX || !ReadFile(file, bytes, sizeof(bytes), &n, NULL) ||
        n != sizeof(bytes) || !CloseHandle(file)) ExitProcess(1);
    __builtin_memcpy(&pe, bytes + 60, sizeof(pe));
    if (pe > sizeof(bytes) - 56) ExitProcess(2);
    __builtin_memcpy(&base, bytes + pe + 48, sizeof(base));
    if (!base || VirtualAlloc(base, 65536, 0x2000, 4) != base) ExitProcess(3);
    H dll = LoadLibraryA("api-ms-win-crt-string-l1-1-0.dll");
    if (!dll || dll == base) ExitProcess(4);
    typedef const char *(*Search)(const char *, int);
    Search find = (Search)GetProcAddress(dll, "strchr");
    const char *s = "relocated";
    if (!find || find(s, 'l') != s + 2 || find(s, '!')) ExitProcess(5);
    if (!VirtualFree(base, 0, 0x8000)) ExitProcess(6);
    ExitProcess(0);
}
