// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetTempFileNameW(const uint16_t *, const uint16_t *, U, uint16_t *);
API H CreateFileW(const uint16_t *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API int CloseHandle(H);
API int DeleteFileW(const uint16_t *);
API int WritePrivateProfileStringW(const uint16_t *, const uint16_t *, const uint16_t *, const uint16_t *);
API __declspec(noreturn) void ExitProcess(U);

static uint16_t path[260];
static void check(const char *text, U code) {
    char buf[128];
    U n;
    H file = CreateFileW(path, 0x80000000, 1, 0, 3, 0, 0);
    if (file == UINTPTR_MAX || !ReadFile(file, buf, sizeof(buf), &n, 0) || !CloseHandle(file))
        ExitProcess(code);
    for (U i = 0; i < n; ++i)
        if (!text[i] || buf[i] != text[i]) ExitProcess(code);
    if (text[n]) ExitProcess(code);
}

void mainCRTStartup(void) {
    if (!GetTempFileNameW(L"C:\\Windows\\Temp", L"TST", 0, path) || !DeleteFileW(path))
        ExitProcess(1);
    if (!WritePrivateProfileStringW(L"App", L"Key", L"first", path))
        ExitProcess(2);
    check("[App]\r\nKey=first\r\n", 3);
    if (!WritePrivateProfileStringW(L"Other", L"v", L"", path) ||
        !WritePrivateProfileStringW(L"app", L"KEY", L"second", path) ||
        !WritePrivateProfileStringW(L"APP", L"extra", L"1", path))
        ExitProcess(4);
    check("[App]\r\nKEY=second\r\nextra=1\r\n[Other]\r\nv=\r\n", 5);
    if (!WritePrivateProfileStringW(L"App", L"key", 0, path) ||
        !WritePrivateProfileStringW(L"Other", 0, 0, path))
        ExitProcess(6);
    check("[App]\r\nextra=1\r\n", 7);
    if (!DeleteFileW(path)) ExitProcess(8);
    ExitProcess(0);
}
