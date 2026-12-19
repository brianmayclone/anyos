// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uint64_t T;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API U GetTempPathW(U, W *);
API U GetTempPath2W(U, W *);
API void GetSystemTimeAsFileTime(T *);
API void GetSystemTimePreciseAsFileTime(T *);
API U GetTempFileNameW(const W *, const W *, U, W *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int CloseHandle(H);
API int DeleteFileW(const W *);
API int GetFileTime(H, T *, T *, T *);
API int CompareFileTime(const T *, const T *);
API int SetFileTime(H, const T *, const T *, const T *);
API int GetFileInformationByHandle(H, U *);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

#ifdef _M_IX86
API int FileTimeToDosDateTime(const T *, W *, W *);
API int DosDateTimeToFileTime(W, W, T *);
static void check_dos(void) {
    T ft, zero = 0;
    W date = 1, time = 2;
    if (FileTimeToDosDateTime(&zero, &date, &time) || GetLastError() != 87 || date != 1 || time != 2)
        ExitProcess(11);
    if (!DosDateTimeToFileTime(0x585d, 0xbf7d, &ft) || ft != 133537247980000000ull)
        ExitProcess(12); // 2024-02-29 23:59:58
    ft += 19999999;
    if (!FileTimeToDosDateTime(&ft, &date, &time) || date != 0x585d || time != 0xbf7d)
        ExitProcess(13);
    if (DosDateTimeToFileTime(0x565d, 0, &ft) || DosDateTimeToFileTime(0x21, 30, &ft))
        ExitProcess(14);
    if (!DosDateTimeToFileTime(0xff9f, 0xbf7d, &ft) || !FileTimeToDosDateTime(&ft, &date, &time)
        || date != 0xff9f || time != 0xbf7d)
        ExitProcess(15);
}
#endif

static T ticks(const U *p) { return p[0] | ((T)p[1] << 32); }

static U check(const W *path) {
    T at = 133444736000000000ull, mt = at + 31200000, zero = 0, invalid = 1;
    U info[13], n;
    H h = CreateFileW(path, 0x40000000, 0, 0, 3, 0, 0);
    if (h == UINTPTR_MAX || !WriteFile(h, "a", 1, &n, 0) || n != 1)
        return 2;
    if (!SetFileTime(h, &zero, &at, &mt) || !SetFileTime(h, 0, 0, &zero))
        return 3;
    if (SetFileTime(h, 0, &mt, &invalid) || GetLastError() != 87)
        return 4;
    if (!GetFileInformationByHandle(h, info) || ticks(info+3) != at || ticks(info+5) != mt)
        return 5;
    T created, accessed, written;
    if (!GetFileTime(h, &created, &accessed, &written) || created != ticks(info+1) ||
        accessed != at || written != mt || !GetFileTime(h, 0, 0, 0))
        return 20;
    written = 0;
    if (!GetFileTime(h, 0, 0, &written) || written != mt)
        return 21;
    T boundary = 0xffffffffull, next = boundary + 1;
    if (CompareFileTime(&accessed, &written) != -1 || CompareFileTime(&mt, &written) != 0 ||
        CompareFileTime(&written, &accessed) != 1 || CompareFileTime(&boundary, &next) != -1)
        return 22;
    if (GetFileTime(UINTPTR_MAX, 0, 0, &written) || GetLastError() != 6 || written != mt)
        return 23;
    if (!CloseHandle(h) || SetFileTime(h, 0, 0, &mt) || GetLastError() != 6)
        return 6;
    h = CreateFileW(path, 0x80000000, 0, 0, 3, 0, 0);
    if (h == UINTPTR_MAX || SetFileTime(h, 0, 0, &at) || GetLastError() != 5)
        return 7;
    if (!GetFileInformationByHandle(h, info) || ticks(info+3) != at || ticks(info+5) != mt)
        return 8;
    return CloseHandle(h) ? 0 : 9;
}

void mainCRTStartup(void) {
#ifdef _M_IX86
    check_dos();
#endif
    W dir[260], path[260];
    T before = 0, sample = 0, after = 0;
    GetSystemTimeAsFileTime(&before);
    GetSystemTimePreciseAsFileTime(&sample);
    GetSystemTimeAsFileTime(&after);
    if (!before || sample < before || sample > after)
        ExitProcess(16);
    U n = GetTempPathW(260, dir);
    if (!n || n >= 259 || GetTempPath2W(0, 0) != n + 1)
        ExitProcess(17);
    path[n + 1] = 123;
    if (GetTempPath2W(n, path) != n + 1 || GetTempPath2W(n + 1, path) != n ||
        path[n + 1] != 123 || path[n] || path[n - 1] != '\\')
        ExitProcess(18);
    for (U i = 0; i <= n; ++i)
        if (path[i] != dir[i])
            ExitProcess(19);
    if (!GetTempFileNameW(dir, L"FTM", 0, path))
        ExitProcess(1);
    U rc = check(path);
    if (!DeleteFileW(path) && !rc)
        rc = 10;
    ExitProcess(rc);
}
