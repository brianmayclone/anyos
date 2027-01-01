// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API U GetModuleFileNameW(U, W *, U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API __declspec(noreturn) void ExitProcess(U);
API U MsiGetFileVersionW(const W *, W *, U *, W *, U *);
void mainCRTStartup(void) {
    W path[260], v[32], l[16];
    U m = LoadLibraryA("msi.dll"), nv = 2, nl = 16;
    if (!m || GetProcAddress(m, "MsiGetFileVersionW") != MsiGetFileVersionW ||
        GetProcAddress(m, (const char *)195) != MsiGetFileVersionW)
        ExitProcess(1);
    if (!GetModuleFileNameW(0, path, 260) ||
        MsiGetFileVersionW(path, v, &nv, l, &nl) != 234 || nv != 9 || nl != 4 ||
        v[0] != '5' || v[1] || l[4])
        ExitProcess(2);
    // The setup of Visual C++ 2008 asks for the version and looks for two more functions.
    typedef U(__stdcall *Version)(U *);
    Version version = (Version)GetProcAddress(m, "DllGetVersion");
    U info[5] = {sizeof info};
    if (!version || version(info) || info[1] != 5 || info[2] || info[3] < 7601 || info[4] != 2) ExitProcess(7);
    info[0] = 12;
    if (version(info) != 0x80070057) ExitProcess(8);
    if (!GetProcAddress(m, "MsiSequenceW") || !GetProcAddress(m, "MsiSetFeatureStateW")) ExitProcess(9);
    nv = 32;
    if (MsiGetFileVersionW(path, v, &nv, 0, 0) || nv != 9)
        ExitProcess(3);
    for (U i = 0; i <= 9; ++i)
        if (v[i] != L"5.7.11.13"[i] || (i < 4 && l[i] != L"1033"[i]))
            ExitProcess(4);
    if (MsiGetFileVersionW(L"C:\\missing-version.exe", v, &nv, 0, 0) != 2)
        ExitProcess(5);
    if (MsiGetFileVersionW(L"C:\\Windows\\SysWOW64\\wxe32.dll", v, &nv, 0, 0) != 1006)
        ExitProcess(6);
    ExitProcess(0);
}
