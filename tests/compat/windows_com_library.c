// SPDX-License-Identifier: MIT
#include <stdint.h>
#define IMPORT __declspec(dllimport) __stdcall
IMPORT uintptr_t CoLoadLibrary(const uint16_t *, int);
IMPORT void CoFreeLibrary(uintptr_t);
IMPORT uintptr_t GetProcAddress(uintptr_t, const char *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
void mainCRTStartup(void) {
    for (int automatic = 0; automatic <= 1; ++automatic) {
        uintptr_t lib = CoLoadLibrary(L"kernel32.dll", automatic);
        if (!lib || !GetProcAddress(lib, "GetCurrentThreadId"))
            ExitProcess(10 + automatic);
        CoFreeLibrary(lib);
    }
    if (CoLoadLibrary(L"wxe-no-such-library-2019.dll", 0))
        ExitProcess(12);
    ExitProcess(0);
}
