// SPDX-License-Identifier: MIT
// One public Win64 request crosses the native 256 MiB transfer boundary.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t Handle;
typedef uint32_t U;
#define API __declspec(dllimport)
API void ExitProcess(U);
API void *VirtualAlloc(void *, size_t, U, U);
API int VirtualFree(void *, size_t, U);
API Handle CreateFileW(const uint16_t *, U, U, void *, U, U, Handle);
API int WriteFile(Handle, const void *, U, U *, void *);
API int ReadFile(Handle, void *, U, U *, void *);
API int CloseHandle(Handle);
API int DeleteFileW(const uint16_t *);
API int SetFilePointerEx(Handle, int64_t, int64_t *, U);
API int GetFileSizeEx(Handle, int64_t *);
API U GetLastError(void);
API Handle CreateEventW(void *, int, int, const uint16_t *);
API U WaitForSingleObject(Handle, U);

static U value(U i) { return i * 0x9e3779b9u + 17; }

void mainCRTStartup(void) {
    const U len = (256u << 20) + 65540;
    static const uint16_t path[] = L"C:\\wxe-large.bin";
    U *buf = VirtualAlloc(NULL, len + 4, 0x3000, 4);
    if (!buf) ExitProcess(1);
    Handle h = CreateFileW(path, 0xc0000000, 0, NULL, 2, 0x80, 0);
    if (h == UINTPTR_MAX) ExitProcess(2);
    for (U i = 0; i < len / 4; ++i) buf[i] = value(i);
    U n = 0;
    if (!WriteFile(h, buf, len, &n, NULL)) ExitProcess(1000 + GetLastError());
    int64_t size;
    if (n != len || !GetFileSizeEx(h, &size) || size != len) ExitProcess(3);
    if (!SetFilePointerEx(h, 0, &size, 0) || size) ExitProcess(4);
    for (U i = 0; i <= len / 4; ++i) buf[i] = 0;
    if (!ReadFile(h, buf, len + 4, &n, NULL) || n != len || buf[len / 4]) ExitProcess(5);
    for (U i = 0; i < len / 4; ++i)
        if (buf[i] != value(i)) ExitProcess(6);
    if (!ReadFile(h, buf, len, &n, NULL) || n) ExitProcess(7);
    if (!CloseHandle(h)) ExitProcess(9);
    h = CreateFileW(path, 0x80000000, 0, NULL, 3, 0x40000000, 0);
    Handle signal = CreateEventW(NULL, 1, 0, NULL);
    Handle ov[4] = {0, 0, 4, signal};
    if (h == UINTPTR_MAX || !signal || !ReadFile(h, buf, len, &n, ov) ||
        WaitForSingleObject(signal, 0) || ov[0] || ov[1] != len - 4 || n != len - 4)
        ExitProcess(10);
    if (!SetFilePointerEx(h, 0, &size, 1) || size || !CloseHandle(signal)) ExitProcess(11);
    for (U i = 0; i < (len - 4) / 4; ++i)
        if (buf[i] != value(i + 1)) ExitProcess(12);
    if (!CloseHandle(h) || !DeleteFileW(path) || !VirtualFree(buf, 0, 0x8000)) ExitProcess(8);
    ExitProcess(0);
}
