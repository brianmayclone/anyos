// SPDX-License-Identifier: MIT
// Both import paths must observe the same wrapping millisecond clock.
#include <stdint.h>
typedef uint32_t (__stdcall *Timer)(void);
#define API __declspec(dllimport) __stdcall
API uint32_t timeGetTime(void);
API uint32_t GetTickCount(void);
API void Sleep(uint32_t);
API uintptr_t LoadLibraryA(const char *);
API Timer GetProcAddress(uintptr_t, const char *);
API int FreeLibrary(uintptr_t);
API __declspec(noreturn) void ExitProcess(uint32_t);

void mainCRTStartup(void) {
    uint32_t previous = timeGetTime();
    uintptr_t module = LoadLibraryA("WINMM.DLL");
    if (!module) ExitProcess(10);
    Timer timer = GetProcAddress(module, "timeGetTime");
    if (!timer) ExitProcess(11);

    // Check ordering modulo 2^32. Equal readings within one tick are valid.
    for (unsigned i = 0; i < 32; ++i) {
        uint32_t current = timer();
        if (current - previous > INT32_MAX) ExitProcess(12);
        previous = timeGetTime();
        if (previous - current > INT32_MAX) ExitProcess(13);
    }

    // Bracket the measurement to allow preemption and coarse timer ticks.
    uint32_t outer = GetTickCount();
    uint32_t start = timeGetTime();
    uint32_t inner = GetTickCount();
    Sleep(80);
    uint32_t minimum = GetTickCount() - inner;
    uint32_t elapsed = timer() - start;
    uint32_t maximum = GetTickCount() - outer;
    if (elapsed < 48 || elapsed + 32 < minimum || elapsed > maximum + 32) ExitProcess(14);
    if (!FreeLibrary(module)) ExitProcess(15);
    if (timeGetTime() - start < elapsed) ExitProcess(16);
    ExitProcess(0);
}
