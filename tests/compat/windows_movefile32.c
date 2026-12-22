// SPDX-License-Identifier: MIT
// PE32 kernel32 imports, including the ANSI rename used by installers.
#define API __declspec(dllimport) __stdcall
typedef unsigned U;
API void ExitProcess(U);
API U GetTempPathA(U, char *);
API U GetTempFileNameA(const char *, const char *, U, char *);
API U CreateFileA(const char *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int ReadFile(U, void *, U, U *, void *);
API int CloseHandle(U);
API int DeleteFileA(const char *);
API U GetFileAttributesA(const char *);
API U GetLastError(void);
API int MoveFileA(const char *, const char *);
API int MoveFileExA(const char *, const char *, U);
API int MoveFileWithProgressA(const char *, const char *, void *, void *, U);

static U check(char *src, char *dst) {
    U tag = 0x54455354, got = 0, count = 0;
    U file = CreateFileA(src, 0x40000000, 0, 0, 3, 0, 0);
    if (file == ~0u) return 2;
    int ok = WriteFile(file, &tag, 4, &count, 0);
    if (!CloseHandle(file) || !ok || count != 4) return 3;
    if (MoveFileExA(src, dst, 0) || GetLastError() != 183) return 4;
    if (MoveFileA(src, dst) || GetLastError() != 183) return 10;
    if (!MoveFileExA(src, dst, 1) || GetFileAttributesA(src) != ~0u) return 5;
    if (!MoveFileWithProgressA(dst, src, 0, 0, 0) || GetFileAttributesA(dst) != ~0u)
        return 6;
    file = CreateFileA(src, 0x80000000, 0, 0, 3, 0, 0);
    if (file == ~0u) return 7;
    ok = ReadFile(file, &got, 4, &count, 0);
    if (!CloseHandle(file) || !ok || count != 4 || got != tag) return 8;
    if (MoveFileExA(dst, src, 1) || GetLastError() != 2) return 9;
    if (!MoveFileA(src, dst) || GetFileAttributesA(src) != ~0u) return 11;
    return 0;
}

void mainCRTStartup(void) {
    char dir[261], src[261], dst[261];
    U n = GetTempPathA(261, dir);
    if (!n || n >= 261 || !GetTempFileNameA(dir, "Src", 0, src)) ExitProcess(1);
    U result = 1;
    if (GetTempFileNameA(dir, "Dst", 0, dst)) {
        result = check(src, dst);
        DeleteFileA(dst);
    }
    DeleteFileA(src);
    ExitProcess(result);
}
