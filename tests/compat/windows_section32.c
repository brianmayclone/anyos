// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API U CreateFileW(const W *, U, U, void *, U, U, U);
API int DeleteFileW(const W *);
API int CloseHandle(U);
API U GetLastError(void);
API int WriteFile(U, const void *, U, U *, void *);
API int ReadFile(U, void *, U, U *, void *);
API U SetFilePointer(U, int, int *, U);
API U CreateFileMappingW(U, void *, U, U, U, const W *);
API U *MapViewOfFile(U, U, U, U, U);
API int UnmapViewOfFile(const void *);
API int FlushViewOfFile(const void *, U);
API __declspec(noreturn) void ExitProcess(U);
void mainCRTStartup(void) {
    const W *name = L"wxe-section-probe.bin";
    U h = CreateFileW(name, 0xc0000000, 3, 0, 1, 0, 0), n, data[] = {42, 55};
    if (h == UINT32_MAX || !WriteFile(h, data, sizeof data, &n, 0) || n != 8)
        ExitProcess(1);
    U m = CreateFileMappingW(h, 0, 2, 0, 0, 0);
    if (!m || MapViewOfFile(m, 2, 0, 0, 0) || GetLastError() != 5 || !CloseHandle(m))
        ExitProcess(2);
    m = CreateFileMappingW(h, 0, 4, 0, 8, 0);
    if (!m || MapViewOfFile(m, 4, 0, 1, 0) || GetLastError() != 87)
        ExitProcess(3);
    U *a = MapViewOfFile(m, 2, 0, 0, 0);
    volatile U *b = MapViewOfFile(m, 4, 0, 0, 8);
    if (!a || !b || a == b || (((U)a | (U)b) & 65535) || !CloseHandle(m) ||
        a[0] != 42 || b[1] != 55 || SetFilePointer(h, 0, 0, 1) != 8)
        ExitProcess(4);
    a[1] = 77;
    if (b[1] != 77 || !FlushViewOfFile(a, 0) || SetFilePointer(h, 4, 0, 0) != 4 ||
        !ReadFile(h, data, 4, &n, 0) || n != 4 || data[0] != 77 || !CloseHandle(h))
        ExitProcess(5);
    if (!UnmapViewOfFile(a) || b[1] != 77 || !UnmapViewOfFile((const void *)b) ||
        UnmapViewOfFile(a) || !DeleteFileW(name))
        ExitProcess(6);
    if (CreateFileMappingW(UINT32_MAX, 0, 4, 0, 0, 0) || GetLastError() != 87)
        ExitProcess(7);
    m = CreateFileMappingW(UINT32_MAX, 0, 4, 0, 65540, 0);
    a = MapViewOfFile(m, 2, 0, 0, 0);
    b = MapViewOfFile(m, 4, 0, 65536, 4);
    if (!m || !a || !b || *b || !CloseHandle(m))
        ExitProcess(8);
    a[16384] = 1234;
    if (*b != 1234 || !FlushViewOfFile(a, 0) || !UnmapViewOfFile(a) ||
        *b != 1234 || !UnmapViewOfFile((const void *)b))
        ExitProcess(9);
    ExitProcess(0);
}
