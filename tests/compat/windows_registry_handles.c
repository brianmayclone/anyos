// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API long __stdcall RegOpenKeyExW(H, const W *, unsigned, unsigned, H *);
API long __stdcall RegCloseKey(H);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);

enum { COUNT = 512 };
static H handles[COUNT];

void mainCRTStartup(void) {
    // Duplicate a read-only key. Opening an empty relative path under an
    // ordinary HKEY must return an independently closable handle.
    if (RegOpenKeyExW(0x80000001u, L"", 0, 1, &handles[0]))
        ExitProcess(1);
    for (unsigned i = 1; i < COUNT; i++) {
        if (RegOpenKeyExW(handles[0], L"", 0, 1, &handles[i]))
            ExitProcess(1000 + i);
    }
    for (unsigned i = 1; i < COUNT; i += 2) {
        if (RegCloseKey(handles[i]))
            ExitProcess(2);
    }
    for (unsigned i = 1; i < COUNT; i += 2) {
        H old = handles[i];
        if (RegOpenKeyExW(handles[i - 1], L"", 0, 1, &handles[i]) || RegCloseKey(old) != 6)
            ExitProcess(3);
        H denied;
        if (RegOpenKeyExW(handles[i], L"", 0, 2, &denied) != 5)
            ExitProcess(4);
    }
    for (unsigned i = 0; i < COUNT; i++)
        if (RegCloseKey(handles[i]) || RegCloseKey(handles[i]) != 6)
            ExitProcess(5);
    ExitProcess(0);
}
