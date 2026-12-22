// SPDX-License-Identifier: MIT
// A PE32 system DLL must keep its own identity when backed by the WXE runtime.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef int (__stdcall *Version)(U *);
#define API __declspec(dllimport) __stdcall
API U GetModuleHandleA(const char *);
API int GetModuleHandleExA(U, const char *, U *);
API U GetModuleHandleW(const W *);
API U LoadLibraryA(const char *);
API U LoadLibraryW(const W *);
API U GetModuleFileNameA(U, char *, U);
API U GetModuleFileNameW(U, W *, U);
API Version GetProcAddress(U, const char *);
API int FreeLibrary(U);
API void SetLastError(U);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

static int matches(const char *path, const char *lower) {
    for (; *lower; ++path, ++lower) {
        char c = *path;
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != *lower) return 0;
    }
    return !*path;
}

static void check_path(U module) {
    char ansi[260];
    W wide[260];
    for (U i = 0; i < 260; ++i) {
        ansi[i] = '!';
        wide[i] = 0x5555;
    }
    U n = GetModuleFileNameA(module, ansi, 260);
    if (!n || n >= 260 || ansi[n]) ExitProcess(20);
    if (GetModuleFileNameW(module, wide, 260) != n || wide[n]) ExitProcess(21);
    for (U i = 0; i < n; ++i)
        if (!ansi[i] || (uint8_t)ansi[i] != wide[i]) ExitProcess(22);
    if (!matches(ansi, "c:\\windows\\syswow64\\kernel32.dll") &&
        !matches(ansi, "c:\\windows\\system32\\kernel32.dll")) ExitProcess(23);
    if (GetModuleHandleA(ansi) != module || GetModuleHandleW(wide) != module)
        ExitProcess(24);

    // Check truncation, including the boundary where only the terminator
    // fails to fit, and guard the first byte/word beyond the declared buffer.
    for (U size = 1; size <= n + 1; ++size) {
        char a[261];
        W w[261];
        a[size] = a[size - 1] = '!';
        w[size] = w[size - 1] = 0x5555;
        U length = size - 1;
        U expected = size <= n ? size : n;
        SetLastError(0);
        if (GetModuleFileNameA(module, a, size) != expected ||
            (size <= n && GetLastError() != 122)) ExitProcess(25);
        SetLastError(0);
        if (GetModuleFileNameW(module, w, size) != expected ||
            (size <= n && GetLastError() != 122)) ExitProcess(26);
        if (a[length] || w[length] || a[size] != '!' || w[size] != 0x5555)
            ExitProcess(27);
        for (U i = 0; i < length; ++i)
            if (a[i] != ansi[i] || w[i] != wide[i]) ExitProcess(28);
    }
}

void mainCRTStartup(void) {
    U module = GetModuleHandleA("KERNEL32.dll");
    if (!module || module == GetModuleHandleW(0) ||
        GetModuleHandleW(L"kernel32.DLL") != module) ExitProcess(10);
    U a = LoadLibraryA("kernel32.dll"), w = LoadLibraryW(L"KERNEL32.DLL");
    if (a != module || w != module) ExitProcess(11);
    check_path(module);
    Version ansi = GetProcAddress(a, "GetVersionExA");
    Version wide = GetProcAddress(w, "GetVersionExW");
    if (!ansi || !wide) ExitProcess(30);
    U base = 0;
    if (*(const W *)module != 0x5a4d ||
        !GetModuleHandleExA(6, (const char *)ansi, &base) || base != module) ExitProcess(35);
    U va[37], vw[69];
    va[0] = sizeof va;
    vw[0] = sizeof vw;
    if (!ansi(va) || !wide(vw) || !va[1]) ExitProcess(31);
    for (U i = 1; i <= 4; ++i)
        if (va[i] != vw[i]) ExitProcess(32);
    if (!FreeLibrary(w) || !FreeLibrary(a)) ExitProcess(33);
    // The executable imports KERNEL32 directly and keeps its implicit reference.
    if (GetModuleHandleW(L"kernel32.dll") != module ||
        GetProcAddress(module, "GetVersionExA") != ansi ||
        GetProcAddress(module, "GetVersionExW") != wide) ExitProcess(34);
    ExitProcess(0);
}
