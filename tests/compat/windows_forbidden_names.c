// SPDX-License-Identifier: MIT
// Characters that no file name may hold are refused with error 123, for files,
// directories and new names. GetTempPathW clears the rest of its buffer:
// programs append a name to it without the end of the string.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathW(U, W *);
API uintptr_t CreateFileW(const W *, U, U, void *, U, U, uintptr_t);
API int CloseHandle(uintptr_t);
API int DeleteFileW(const W *);
API int CreateDirectoryW(const W *, void *);
API int RemoveDirectoryW(const W *);
API int MoveFileW(const W *, const W *);
API U GetFileAttributesW(const W *);
API uintptr_t FindFirstFileW(const W *, void *);
API int FindClose(uintptr_t);
API U GetLastError(void);
API void SetLastError(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define NONE ((uintptr_t)-1)
enum { WRITE = 0x40000000, CREATE_ALWAYS = 2, OPEN_ALWAYS = 4, INVALID_NAME = 123 };

static W dir[300], path[400], other[400], big[40000];
static U found[160];

static void join(W *out, const W *prefix, const W *name) {
    while (*prefix) *out++ = *prefix++;
    for (const W *d = dir; *d;) *out++ = *d++;
    while (*name) *out++ = *name++;
    *out = 0;
}
static int refused(int failed) {
    const U error = GetLastError();
    SetLastError(0);
    return failed && error == INVALID_NAME;
}

void mainCRTStartup(void) {
    for (U i = 0; i < 300; ++i) dir[i] = 0x101;
    const U n = GetTempPathW(260, dir);
    CHECK(n > 3 && n < 200 && dir[n - 1] == '\\');
    for (U i = n; i < 260; ++i) CHECK(!dir[i]);
    CHECK(dir[260] == 0x101);
    // Too small: the size that is needed with the end, and an empty string.
    other[0] = other[1] = 0x101;
    CHECK(GetTempPathW(n, other) == n + 1 && !other[0] && other[1] == 0x101);
    CHECK(GetTempPathW(0, 0) == n + 1);
    // Not more than 32767 characters are cleared.
    for (U i = 0; i < 40000; ++i) big[i] = 0x101;
    CHECK(GetTempPathW(40000, big) == n && !big[n] && !big[32766] && big[32767] == 0x101);

    join(other, L"", L"wxe plain name");
    DeleteFileW(other);
    uintptr_t file = CreateFileW(other, WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    CHECK(file != NONE && CloseHandle(file));
    static const W bad[] = L"\x01\x1f<>\"|?*";
    for (U i = 0; bad[i]; ++i) {
        W name[] = L"wxe bad _";
        name[8] = bad[i];
        for (U prefix = 0; prefix < 2; ++prefix) {
            join(path, prefix ? L"\\\\?\\" : L"", name);
            CHECK(refused(CreateFileW(path, WRITE, 0, 0, CREATE_ALWAYS, 0, 0) == NONE));
            CHECK(refused(CreateFileW(path, WRITE, 0, 0, OPEN_ALWAYS, 0, 0) == NONE));
            CHECK(refused(!CreateDirectoryW(path, 0)));
            CHECK(refused(GetFileAttributesW(path) == ~0u));
        }
        CHECK(refused(!MoveFileW(other, path)));
    }
    // Wildcards still search, and the long form of a path still works.
    join(path, L"", L"wxe pl*n na?e");
    file = FindFirstFileW(path, found);
    CHECK(file != NONE && FindClose(file));
    join(path, L"\\\\?\\", L"wxe plain name");
    CHECK(GetFileAttributesW(path) != ~0u);
    CHECK(DeleteFileW(path) && GetFileAttributesW(other) == ~0u);
    ExitProcess(0);
}
