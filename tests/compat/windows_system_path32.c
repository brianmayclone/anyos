// SPDX-License-Identifier: MIT
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
API uint32_t LoadLibraryW(const uint16_t *);
API uint32_t LoadLibraryA(const char *);
API uint32_t LoadLibraryExW(const uint16_t *, uint32_t, uint32_t);
API uint32_t GetModuleHandleW(const uint16_t *);
API uint32_t GetLastError(void);
API __declspec(noreturn) void ExitProcess(uint32_t);
void mainCRTStartup(void) {
    uint32_t cab = LoadLibraryA("cabinet.dll");
    if (!cab || LoadLibraryW(L"C:\\Windows\\SysWOW64\\cabinet.dll") != cab ||
        LoadLibraryA("C:/Windows/System32/CABINET") != cab ||
        GetModuleHandleW(L"c:\\windows\\syswow64\\cabinet.dll") != cab)
        ExitProcess(1);
    if (LoadLibraryA("D:\\Windows\\SysWOW64\\cabinet.dll") || GetLastError() != 126 ||
        LoadLibraryA("C:\\Windows\\SysWOW64\\x\\cabinet.dll") ||
        LoadLibraryA("C:\\Windows\\System32a\\cabinet.dll") ||
        LoadLibraryExW(L"C:\\Windows\\SysWOW64\\cabinet.dll", 0, 0x200))
        ExitProcess(2);
    ExitProcess(0);
}
