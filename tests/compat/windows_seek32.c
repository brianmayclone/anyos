// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U CreateFileA(const char *, U, U, void *, U, U, U);
API U GetLastError(void);
API int DeleteFileW(const uint16_t *);
API U CreateFileW(const uint16_t *, U, U, void *, U, U, U);
API int SetEndOfFile(U);
API int FlushFileBuffers(U);
API int SetFilePointerEx(U, int64_t, int64_t *, U);
API int GetFileSizeEx(U, int64_t *);
API int CloseHandle(U);
API int DuplicateHandle(U, U, U, U *, U, int, U);
API int ReadFile(U, void *, U, U *, void *);
API void SetLastError(U);
API __declspec(noreturn) void ExitProcess(U);
void mainCRTStartup(void) {
    U h = CreateFileW(L"seek.exe", 0x80000000u, 7, 0, 3, 0, 0);
    int64_t size = 0, pos = -1;
    if (h == UINT32_MAX || !GetFileSizeEx(h, &size) || size < 8)
        ExitProcess(1);
    SetLastError(87);
    if (!SetFilePointerEx(h, UINT32_MAX, &pos, 0) || pos != UINT32_MAX ||
        !SetFilePointerEx(h, 2, 0, 1) ||
        !SetFilePointerEx(h, 0, &pos, 1) || pos != 0x100000001LL)
        ExitProcess(2);
    if (!SetFilePointerEx(h, -4, &pos, 2) || pos != size - 4 ||
        !SetFilePointerEx(h, -2, &pos, 1) || pos != size - 6)
        ExitProcess(3);
    if (SetFilePointerEx(h, -1, &pos, 0) || SetFilePointerEx(h, 0, &pos, 3) ||
        !SetFilePointerEx(h, 0, &pos, 1) || pos != size - 6)
        ExitProcess(4);
    struct { U handle, canary; } out = {0, 0x12345678};
    if (DuplicateHandle(1, h, UINT32_MAX, &out.handle, 0, 0, 2) ||
        DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &out.handle, 0, 1, 2) ||
        DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &out.handle, 0, 0, 0) ||
        !DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &out.handle, 0, 0, 2) ||
        out.handle == h || out.canary != 0x12345678)
        ExitProcess(5);
    char c = 0;
    U read = 0;
    if (!SetFilePointerEx(out.handle, 0, 0, 0) ||
        !ReadFile(h, &c, 1, &read, 0) || read != 1 || c != 'M' ||
        !SetFilePointerEx(out.handle, 0, &pos, 1) || pos != 1)
        ExitProcess(6);
    if (!CloseHandle(h) || !ReadFile(out.handle, &c, 1, &read, 0) ||
        read != 1 || c != 'Z' || !CloseHandle(out.handle))
        ExitProcess(7);
    // WXE uses UTF-8 for its ANSI code page. Both APIs share handles and paths.
    h = CreateFileA("seek-\xc3\xbc.tmp", 0x40000000u, 0, 0, 1, 0, 0);
    if (h == UINT32_MAX)
        ExitProcess(8);
    if (CreateFileW(L"seek-\u00fc.tmp", 0x80000000u, 7, 0, 3, 0, 0) != UINT32_MAX ||
        GetLastError() != 32 || !CloseHandle(h))
        ExitProcess(9);
    h = CreateFileW(L"seek-\u00fc.tmp", 0x80000000u, 7, 0, 3, 0, 0);
    if (h == UINT32_MAX || !CloseHandle(h) || !DeleteFileW(L"seek-\u00fc.tmp"))
        ExitProcess(10);
    if (CreateFileA("seek-\xc3\xbc.tmp", 0x80000000u, 7, 0, 3, 0, 0) != UINT32_MAX ||
        GetLastError() != 2)
        ExitProcess(11);
    h = CreateFileW(L"seek-resize.tmp", 0xc0000000u, 7, 0, 1, 0, 0);
    if (h == UINT32_MAX || !DuplicateHandle(UINT32_MAX, h, UINT32_MAX, &out.handle, 0, 0, 2))
        ExitProcess(12);
    if (!SetFilePointerEx(h, 8193, 0, 0) || !SetEndOfFile(out.handle) || !FlushFileBuffers(out.handle) ||
        !GetFileSizeEx(h, &size) || size != 8193 ||
        !SetFilePointerEx(out.handle, 0, &pos, 1) || pos != size)
        ExitProcess(13);
    if (!SetFilePointerEx(out.handle, 2, 0, 0) || !SetEndOfFile(h) ||
        !GetFileSizeEx(out.handle, &size) || size != 2 || !CloseHandle(h) ||
        !CloseHandle(out.handle) || SetEndOfFile(out.handle) || GetLastError() != 6 ||
        FlushFileBuffers(out.handle) || GetLastError() != 6)
        ExitProcess(14);
    h = CreateFileW(L"seek-resize.tmp", 0x80000000u, 7, 0, 3, 0, 0);
    if (h == UINT32_MAX || SetEndOfFile(h) || GetLastError() != 5 ||
        FlushFileBuffers(h) || GetLastError() != 5 ||
        !GetFileSizeEx(h, &size) || size != 2 || !CloseHandle(h) || !DeleteFileW(L"seek-resize.tmp"))
        ExitProcess(15);
    ExitProcess(0);
}
