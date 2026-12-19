// SPDX-License-Identifier: MIT
// Test Win32 string lengths in bytes and UTF-16 code units.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API int WideCharToMultiByte(uint32_t, uint32_t, const uint16_t *, int, char *, int, const char *, int *);
API uint32_t GetLastError(void);
API void SetLastError(uint32_t);
API int lstrlenA(const char *);
API int lstrlenW(const uint16_t *);
API __declspec(noreturn) void ExitProcess(uint32_t);
void mainCRTStartup(void) {
    static const uint16_t pair[] = { 'A', 0xd83d, 0xde00, 0, 'x' };
    if (lstrlenA(0) || lstrlenA("") || lstrlenA("a\0b") != 1 || lstrlenA("\xc3\xa4") != 2)
        ExitProcess(1);
    if (lstrlenW(0) || lstrlenW(L"") || lstrlenW(pair) != 3 || lstrlenW(L"abc") != 3)
        ExitProcess(2);
    char bytes[8];
    int used = 1;
    // PE32 resolves the legacy code pages to UTF-8. Win64 uses ANSI 1252.
#ifdef _M_X64
    if (WideCharToMultiByte(0, 0, pair, -1, 0, 0, "?", &used) != 3 || !used)
        ExitProcess(3);
    for (unsigned cp = 0; cp <= 3; ++cp) {
        if (cp == 2) continue;
        used = 1;
        if (WideCharToMultiByte(cp, 0, L"\u00fc", -1, bytes, 8, "?", &used) != 2 || used ||
            (unsigned char)bytes[0] != 0xfc || bytes[1])
            ExitProcess(4);
    }
#else
    if (WideCharToMultiByte(0, 0, pair, -1, 0, 0, "?", &used) != 6 || used)
        ExitProcess(3);
    for (unsigned cp = 0; cp <= 3; ++cp) {
        if (cp == 2) continue;
        used = 1;
        if (WideCharToMultiByte(cp, 0, L"\u00fc", -1, bytes, 8, "?", &used) != 3 || used ||
            (unsigned char)bytes[0] != 0xc3 || (unsigned char)bytes[1] != 0xbc || bytes[2])
            ExitProcess(4);
    }
#endif
    SetLastError(0);
    if (WideCharToMultiByte(65001, 0, pair, -1, bytes, 8, 0, &used) || GetLastError() != 87)
        ExitProcess(5);
    SetLastError(0);
    if (WideCharToMultiByte(65001, 0, pair, -1, bytes, 8, "?", 0) || GetLastError() != 87)
        ExitProcess(7);
    if (WideCharToMultiByte(1252, 0, L"\u4e00", -1, bytes, 8, "!", &used) != 2 || !used ||
        bytes[0] != '!' || bytes[1])
        ExitProcess(6);
    ExitProcess(0);
}
