// SPDX-License-Identifier: MIT
// Main executable path, with an ASCII installation path for the A/W comparison.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API U GetModuleFileNameA(H, char *, U);
API U GetModuleFileNameW(H, W *, U);
API H GetModuleHandleW(const W *);
API void SetLastError(U);
API U GetLastError(void);
API void ExitProcess(U);

static U check(H module, const W *path, U length) {
    U failures = 0;
    for (U size = 1; size <= length + 1; ++size) {
        char a[513];
        W w[513];
        a[size] = a[size - 1] = '!';
        w[size] = w[size - 1] = 0x5555;
        SetLastError(701);
        U na = GetModuleFileNameA(module, a, size);
        U ea = GetLastError();
        SetLastError(702);
        U nw = GetModuleFileNameW(module, w, size);
        U ew = GetLastError();
        U expected = size <= length ? size : length;
        if (na != expected || nw != expected || a[size-1] || w[size-1] ||
            a[size] != '!' || w[size] != 0x5555) ExitProcess(304);
        for (U i = 0; i + 1 < size; ++i)
            if (w[i] != path[i] || (uint8_t)a[i] != path[i]) ExitProcess(305);
        if (size <= length) {
            if (ea != 122 && ea != 701) ExitProcess(306);
            if (ew != 122 && ew != 702) ExitProcess(307);
            if (ea == 701) failures |= size == 1 ? 1 : 4;
            if (ew == 702) failures |= size == 1 ? 2 : 8;
        }
    }
    return failures;
}

void mainCRTStartup(void) {
    W path[512];
    U length = GetModuleFileNameW(0, path, 512);
    H image = GetModuleHandleW(0);
    if (!image || length < 2 || length >= 512 || path[length]) ExitProcess(308);
    U implicit = check(0, path, length);
    U explicit_image = check(image, path, length);
    ExitProcess(implicit | (explicit_image << 4));
}
