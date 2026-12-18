// SPDX-License-Identifier: MIT
// Test Win32 string lengths in bytes and UTF-16 code units.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API int lstrlenA(const char *);
API int lstrlenW(const uint16_t *);
API __declspec(noreturn) void ExitProcess(uint32_t);
void mainCRTStartup(void) {
    static const uint16_t pair[] = { 'A', 0xd83d, 0xde00, 0, 'x' };
    if (lstrlenA(0) || lstrlenA("") || lstrlenA("a\0b") != 1 || lstrlenA("\xc3\xa4") != 2)
        ExitProcess(1);
    if (lstrlenW(0) || lstrlenW(L"") || lstrlenW(pair) != 3 || lstrlenW(L"abc") != 3)
        ExitProcess(2);
    ExitProcess(0);
}
