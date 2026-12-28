// SPDX-License-Identifier: MIT
// Run the math block of windows_ucrt_numbers.h through ARM64 import thunks.
#include <stdint.h>
#include <stddef.h>
#define IMPORT __declspec(dllimport)
int _fltused = 0;
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT int *_errno(void);
IMPORT unsigned _statusfp(void);
IMPORT unsigned _clearfp(void);
IMPORT int _dsign(double);
IMPORT float sqrtf(float);
IMPORT float logf(float);
IMPORT float roundf(float);
IMPORT int wcsncmp(const uint16_t *, const uint16_t *, size_t);
IMPORT void *_o__aligned_malloc(size_t, size_t);
IMPORT void _o__aligned_free(void *);
IMPORT float _o_ceilf(float);
IMPORT int _o_wcscat_s(uint16_t *, size_t, const uint16_t *);
#include "math_probe.h"

static void check_status(void) {
    // As in windows_ucrt_util.h, test sticky exceptions independently of errno.
    // Generate them with real divisions to check the FPSR to CRT translation.
    double quotient;
    _clearfp();
    __asm__ volatile("fdiv %d0, %d1, %d2" : "=w"(quotient) : "w"(1.0), "w"(0.0));
    if (_statusfp() != 8 || quotient != __builtin_inf()) ExitProcess(2301);
    __asm__ volatile("fdiv %d0, %d1, %d1" : "=w"(quotient) : "w"(0.0));
    if (_statusfp() != 0x18 || _clearfp() != 0x18 || _statusfp()) ExitProcess(2302);
}

void mainCRTStartup(void) {
    int result = shared_math();
    if (result) ExitProcess(result);
    int *error = _errno();
    *error = 0;
    if (_dsign(sqrt(-0.0)) != 0x8000 || _dsign(0.0) ||
        !_fdsign(sqrtf(-0.0f)) || !_fdsign(roundf(-0.25f)) ||
        roundf(2.5f) != 3 || roundf(-2.5f) != -3 || *error) ExitProcess(2303);
    if (log(-0.0) != -__builtin_inf() || *error != 34) ExitProcess(2304);
    *error = 0;
    if (logf(0.0f) != -__builtin_inff() || *error != 34) ExitProcess(2305);
    *error = 0;
    if (_fdclass(sqrtf(-1.0f)) != 2 || *error != 33) ExitProcess(2306);
    *error = 0;
    if (pow(-0.0, -3) != -__builtin_inf() || *error != 34) ExitProcess(2307);
    *error = 0;
    if (powf(-0.0f, -3.0f) != -__builtin_inff() || *error != 34) ExitProcess(2308);
    check_status();
    if (!split_components()) ExitProcess(2309);
    unsigned char *aligned = _o__aligned_malloc(129, 64);
    if (!aligned || ((uintptr_t)aligned & 63)) ExitProcess(2310);
    aligned[128] = 1;
    _o__aligned_free(aligned);
    uint16_t path[5] = L"ab";
    if (_o_ceilf(-1.25f) != -1 || _o_wcscat_s(path, 5, L"cd") ||
        wcsncmp(path, L"abcd", 5) || _o_wcscat_s(path, 5, L"e") != 34 || *path)
        ExitProcess(2311);
    ExitProcess(42);
}
