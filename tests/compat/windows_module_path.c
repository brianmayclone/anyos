// SPDX-License-Identifier: MIT
// Compare A and W using ASCII paths for the main image and kernel32.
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

#ifdef RETRY_PATH
// Retry from a one-unit buffer. Check both policies against a full-size
// read. A failure bit denotes only an empty result at the very first call.
static U retry(int wide, int by_error, const W *path, U length) {
    W w[513];
    char a[513];
    for (U size = 1; size <= 512; size *= 2) {
        w[size] = w[size - 1] = 0x5555;
        a[size] = a[size - 1] = '!';
        SetLastError(0);
        U n = wide ? GetModuleFileNameW(0, w, size) : GetModuleFileNameA(0, a, size);
        U error = GetLastError();
        if (n != (length < size ? length : size)) ExitProcess(310);
        if (wide ? w[size] != 0x5555 : a[size] != '!') ExitProcess(311);
        U copied = n == size ? n - 1 : n;
        for (U i = 0; i <= copied; ++i) {
            U unit = wide ? w[i] : (uint8_t)a[i];
            if (unit != (i == copied ? 0 : path[i])) ExitProcess(312);
        }
        if (by_error ? error == 122 : n == size) continue;
        if (size == 1 && !error) return 1;
        if (copied != length) ExitProcess(313);
        return 0;
    }
    ExitProcess(314);
    return 0;
}
#else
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
#ifdef DLL_PATH
            // The DLL comparison distinguishes a uniform result from a
            // single failing capacity. Keep the original aggregate mode.
            if (size > 1 && (ea == 701) != !!(failures & 1)) ExitProcess(316);
            if (size > 1 && (ew == 702) != !!(failures & 2)) ExitProcess(317);
#endif
            if (ea == 701) failures |= size == 1 ? 1 : 4;
            if (ew == 702) failures |= size == 1 ? 2 : 8;
        }
    }
    return failures;
}

#endif

void mainCRTStartup(void) {
    W path[512];
    U length = GetModuleFileNameW(0, path, 512);
    H image = GetModuleHandleW(0);
    if (!image || length < 2 || length >= 512 || path[length]) ExitProcess(308);
#ifdef RETRY_PATH
    U result = 0;
    for (int wide = 0; wide <= 1; ++wide) {
        if (retry(wide, 0, path, length)) ExitProcess(315);
        result |= retry(wide, 1, path, length) << wide;
    }
    ExitProcess(result);
#elif defined(DLL_PATH)
    U main_errors = check(image, path, length);
    H dll = GetModuleHandleW(L"kernel32.dll");
    if (!dll || dll == image) ExitProcess(318);
    length = GetModuleFileNameW(dll, path, 512);
    const W suffix[] = L"kernel32.dll";
    U count = sizeof suffix / sizeof *suffix - 1;
    if (length <= count || length >= 512 || path[length]) ExitProcess(319);
    W separator = path[length - count - 1];
    if (separator != '/' && separator != '\\') ExitProcess(320);
    for (U i = 0; i < count; ++i) {
        W c = path[length - count + i];
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != suffix[i]) ExitProcess(321);
    }
    ExitProcess(main_errors | (check(dll, path, length) << 4));
#else
    U implicit = check(0, path, length);
    U explicit_image = check(image, path, length);
    ExitProcess(implicit | (explicit_image << 4));
#endif
}
