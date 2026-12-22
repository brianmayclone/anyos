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
API U GetPrivateProfileIntA(const char *, const char *, U, const char *);
API U GetPrivateProfileIntW(const uint16_t *, const uint16_t *, U, const uint16_t *);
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
    char file[260];
    for (U i = 0; i < sizeof file; ++i)
        if (!(file[i] = (char)path[i])) break;
    if (GetPrivateProfileIntA("app", "EXTRA", 42, file) != 1 ||
        GetPrivateProfileIntW(L"App", L"missing", 42, path) != 42)
        ExitProcess(9);
    if (!WritePrivateProfileStringW(L"App", L"extra", L"0xAf", path) ||
        GetPrivateProfileIntW(L"App", L"extra", 0, path) != 175 ||
        !WritePrivateProfileStringW(L"App", L"extra", L"-12", path) ||
        GetPrivateProfileIntA("App", "extra", 0, file) != (U)-12)
        ExitProcess(10);
    if (!DeleteFileW(path)) ExitProcess(8);
    ExitProcess(0);
}
