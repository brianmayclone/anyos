// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API int QueryPerformanceCounter(uint64_t *);
API int QueryPerformanceFrequency(uint64_t *);
API uint64_t GetTickCount64(void);
API unsigned GetTickCount(void);
API void Sleep(unsigned);
API __declspec(noreturn) void ExitProcess(unsigned);
#ifdef _M_X64
API unsigned NtQueryPerformanceCounter(uint64_t *, uint64_t *);
#endif

void mainCRTStartup(void) {
    uint64_t rate, start, end, previous, now;
    if (!QueryPerformanceFrequency(&rate) || rate != 10000000 ||
        !QueryPerformanceCounter(&start)) ExitProcess(1);
    previous = start;
    int precise = 0;
    for (unsigned i = 0; i < 2048; ++i) {
        if (!QueryPerformanceCounter(&now) || now < previous) ExitProcess(2);
        if (now > previous && now - previous < 10000) precise = 1;
        previous = now;
    }
    // Run on a calibrated x86 guest. The PIT-only fallback has 1 ms resolution.
    if (!precise) ExitProcess(3);
#ifdef _M_X64
    uint64_t native_rate;
    if (NtQueryPerformanceCounter(&now, &native_rate) || native_rate != rate ||
        now < previous) ExitProcess(4);
#endif
    if (!QueryPerformanceCounter(&start)) ExitProcess(5);
    uint64_t ms = GetTickCount64();
    unsigned short_ms = GetTickCount();
    Sleep(50);
    unsigned elapsed = GetTickCount() - short_ms;
    uint64_t elapsed64 = GetTickCount64() - ms;
    if (!QueryPerformanceCounter(&end) || end < start || elapsed < 40 ||
        elapsed64 < 40 || elapsed64 > 5000 || elapsed > elapsed64 + 1 ||
        end - start + 10000 < elapsed64 * 10000 ||
        end - start > (elapsed64 + 100) * 10000) ExitProcess(6);
    ExitProcess(0);
}
