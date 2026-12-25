// SPDX-License-Identifier: MIT
// NtReadFile and NtWriteFile with a byte offset, at the end of the file, and
// next to other transfers of the same handle.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API U GetTempPathW(U, wchar_t *);
API U GetTempFileNameW(const wchar_t *, const wchar_t *, U, wchar_t *);
API H CreateFileW(const wchar_t *, U, U, void *, U, U, H);
API int ReadFile(H, void *, U, U *, void *);
API int WriteFile(H, const void *, U, U *, void *);
API int GetOverlappedResult(H, void *, U *, int);
API U SetFilePointer(H, int, int *, U);
API int LockFile(H, U, U, U, U);
API int UnlockFile(H, U, U, U, U);
API int LockFileEx(H, U, U, U, U, void *);
API int UnlockFileEx(H, U, U, U, void *);
API int CloseHandle(H);
API H CreateThread(void *, size_t, U(__stdcall *)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int GetExitCodeThread(H, U *);
API U NtWriteFile(H, H, void *, void *, void *, const void *, U, const int64_t *, const U *);
#ifdef _WIN64
API U NtReadFile(H, H, void *, void *, void *, void *, U, const int64_t *, const U *);
API H CreateEventW(void *, int, int, const wchar_t *);
#endif

typedef struct { uintptr_t status, information; } Io;
typedef struct { uintptr_t internal, high; U offset, offset_high; H event; } Overlapped;
enum { BLOCK = 64, ROUNDS = 3000, FAILED = 1000 };
static H shared;
static unsigned char all[2 * BLOCK * ROUNDS];

static U put(H h, const void *data, U len, int64_t at, U *done) {
    Io io = {1, 0};
    U status = NtWriteFile(h, 0, 0, 0, &io, data, len, &at, 0);
    *done = (U)io.information;
    return status;
}
static int content(H h, const char *want, U len) {
    char got[64];
    U n = 0;
    if (SetFilePointer(h, 0, 0, 0) || !ReadFile(h, got, sizeof got, &n, 0) || n != len) return 0;
    for (U i = 0; i < len; ++i) if (got[i] != want[i]) return 0;
    return 1;
}
// Even blocks through the native call, odd blocks through WriteFile.
static U __stdcall native_blocks(void *unused) {
    unsigned char block[BLOCK];
    (void)unused;
    for (U i = 0; i < ROUNDS; ++i) {
        U n = 0;
        for (U k = 0; k < BLOCK; ++k) block[k] = (unsigned char)(i * 2 + 1);
        if (put(shared, block, BLOCK, (int64_t)i * 2 * BLOCK, &n) || n != BLOCK) return FAILED + i;
    }
    return 0;
}
static U __stdcall win32_blocks(void *unused) {
    unsigned char block[BLOCK];
    (void)unused;
    for (U i = 0; i < ROUNDS; ++i) {
        U n = 0;
        Overlapped o = {.offset = (i * 2 + 1) * BLOCK};
        for (U k = 0; k < BLOCK; ++k) block[k] = (unsigned char)(i * 2 + 2);
        if (!WriteFile(shared, block, BLOCK, &n, &o) &&
            (GetLastError() != 997 || !GetOverlappedResult(shared, &o, &n, 1))) return FAILED + i;
        if (n != BLOCK) return FAILED + i;
    }
    return 0;
}

void mainCRTStartup(void) {
    wchar_t dir[260], path[260];
    U n = 0, code = 0;
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"nto", 0, path)) ExitProcess(1);
    H h = CreateFileW(path, 0xc0000000u, 0, 0, 2, 0x04000000, 0); // DELETE_ON_CLOSE
    if (h == UINTPTR_MAX || !WriteFile(h, "0123456789", 10, &n, 0) || n != 10) ExitProcess(2);
    // A synchronous handle continues behind the transfer.
    if (put(h, "AB", 2, 2, &n) || n != 2 || SetFilePointer(h, 0, 0, 1) != 4) ExitProcess(10);
    if (!content(h, "01AB456789", 10)) ExitProcess(11);
    // -1 writes at the end of the file, -2 at the current position.
    if (SetFilePointer(h, 1, 0, 0) != 1 || put(h, "CD", 2, -1, &n) || n != 2 ||
        !content(h, "01AB456789CD", 12)) ExitProcess(12);
    if (SetFilePointer(h, 1, 0, 0) != 1 || put(h, "E", 1, -2, &n) || n != 1 ||
        !content(h, "0EAB456789CD", 12)) ExitProcess(13);
    if (put(h, "x", 1, -3, &n) != 0xc000000du) ExitProcess(14);
    U got = 9;
    if (SetFilePointer(h, 0, 0, 2) != 12 || !ReadFile(h, &code, 1, &got, 0) || got) ExitProcess(15);
#ifdef _WIN64
    Io io = {1, 0};
    char text[4] = {0};
    int64_t at = 5;
    H event = CreateEventW(0, 1, 0, 0);
    if (!event || NtReadFile(h, event, 0, 0, &io, text, 3, &at, 0) || io.information != 3 ||
        text[0] != '5' || text[2] != '7' || SetFilePointer(h, 0, 0, 1) != 8) ExitProcess(20);
    if (WaitForSingleObject(event, 0)) ExitProcess(21);
    at = 12;
    if (NtReadFile(h, 0, 0, 0, &io, text, 1, &at, 0) != 0xc0000011u) ExitProcess(22);
#endif
    CloseHandle(h);
    // The lock of one handle holds off the other.
    h = CreateFileW(path, 0xc0000000u, 3, 0, 2, 0, 0);
    H other = CreateFileW(path, 0xc0000000u, 3, 0, 3, 0, 0);
    if (h == UINTPTR_MAX || other == UINTPTR_MAX || !LockFile(h, 0, 0, 4, 0)) ExitProcess(30);
    if (put(other, "no", 2, 2, &n) != 0xc0000054u) ExitProcess(31);
    if (put(other, "ok", 2, 4, &n) || n != 2 || !UnlockFile(h, 0, 0, 4, 0)) ExitProcess(32);
    // LockFileEx takes the start from OVERLAPPED, also above 4 GB.
    Overlapped place = {.internal = 7, .high = 7, .offset = 4, .offset_high = 0};
    Overlapped far = {.offset = 4, .offset_high = 1};
    if (!LockFileEx(h, 3, 0, 4, 0, &place) || place.internal || place.high) ExitProcess(33);
    if (LockFileEx(other, 3, 0, 1, 0, &place) || GetLastError() != 33) ExitProcess(34);
    if (!LockFileEx(other, 3, 0, 1, 0, &far) || !UnlockFileEx(other, 0, 1, 0, &far)) ExitProcess(35);
    if (put(other, "ok", 2, 2, &n) || put(other, "no", 2, 4, &n) != 0xc0000054u) ExitProcess(36);
    if (UnlockFileEx(h, 0, 3, 0, &place) || GetLastError() != 158) ExitProcess(37);
    if (!UnlockFileEx(h, 0, 4, 0, &place) || !LockFileEx(other, 1, 0, 1, 0, &place)) ExitProcess(38);
    if (LockFileEx(h, 1, 0, 1, 0, 0) || GetLastError() != 87) ExitProcess(39);
    CloseHandle(other);
    CloseHandle(h);
    shared = CreateFileW(path, 0xc0000000u, 0, 0, 2, 0x44000000, 0); // OVERLAPPED
    if (shared == UINTPTR_MAX) ExitProcess(40);
    H t[2] = {CreateThread(0, 0, native_blocks, 0, 0, 0), CreateThread(0, 0, win32_blocks, 0, 0, 0)};
    for (int i = 0; i < 2; ++i) {
        if (!t[i] || WaitForSingleObject(t[i], 60000) || !GetExitCodeThread(t[i], &code)) ExitProcess(41);
        if (code) ExitProcess(42 + i);
    }
    Overlapped o = {0};
    if (!ReadFile(shared, all, sizeof all, &n, &o) && !GetOverlappedResult(shared, &o, &n, 1)) ExitProcess(44);
    if (n != sizeof all) ExitProcess(45);
    for (U i = 0; i < n; ++i) if (all[i] != (unsigned char)(i / BLOCK + 1)) ExitProcess(46);
    ExitProcess(CloseHandle(shared) ? 0 : 47);
}
