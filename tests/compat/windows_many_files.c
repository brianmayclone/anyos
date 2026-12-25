// SPDX-License-Identifier: MIT
// Keeps thousands of small files open at once, as Steam and installers do
// while they write them. Exits with 0 or the number of the failed step.
typedef void *HANDLE;
typedef unsigned long DWORD;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(unsigned);
API(int) CreateDirectoryA(const char *, void *);
API(int) RemoveDirectoryA(const char *);
API(HANDLE) CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
API(int) ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
API(int) WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
API(DWORD) SetFilePointer(HANDLE, long, long *, DWORD);
API(int) DuplicateHandle(HANDLE, HANDLE, HANDLE, HANDLE *, DWORD, int, DWORD);
API(HANDLE) GetCurrentProcess(void);
API(int) CloseHandle(HANDLE);
API(int) DeleteFileA(const char *);
#define NULL ((void *)0)
#define INVALID_HANDLE_VALUE ((HANDLE)-1)
enum { COUNT = 3000, READ = 0x80000000, WRITE = 0x40000000, SHARE_READ = 1, CREATE_ALWAYS = 2, OPEN_EXISTING = 3, SAME_ACCESS = 2 };
static HANDLE files[COUNT];

static void name(char *out, int n) {
    const char *prefix = "C:\\many-files\\";
    while (*prefix) *out++ = *prefix++;
    for (int d = 1000; d; d /= 10) *out++ = (char)('0' + n / d % 10);
    *out = 0;
}

static int test(void) {
    char path[32];
    DWORD n, value;
    CreateDirectoryA("C:\\many-files", NULL);
    for (int i = 0; i < COUNT; ++i) {
        name(path, i);
        files[i] = CreateFileA(path, (DWORD)READ | WRITE, SHARE_READ, NULL, CREATE_ALWAYS, 0, NULL);
        if (files[i] == INVALID_HANDLE_VALUE) return 1;
    }
    for (DWORD i = 0; i < COUNT; ++i)
        if (!WriteFile(files[i], &i, 4, &n, NULL) || n != 4) return 2;
    HANDLE copy;
    if (!DuplicateHandle(GetCurrentProcess(), files[COUNT - 1], GetCurrentProcess(), &copy, 0, 0, SAME_ACCESS)) return 3;
    if (SetFilePointer(copy, 0, NULL, 0) || !ReadFile(copy, &value, 4, &n, NULL) || value != COUNT - 1) return 4;
    CloseHandle(copy);
    for (int i = 0; i < COUNT; ++i)
        if (!CloseHandle(files[i])) return 5;
    for (DWORD i = 0; i < COUNT; ++i) {
        name(path, (int)i);
        HANDLE file = CreateFileA(path, (DWORD)READ, 0, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE || !ReadFile(file, &value, 4, &n, NULL) || n != 4 || value != i) return 6;
        CloseHandle(file);
        if (!DeleteFileA(path)) return 7;
    }
    return RemoveDirectoryA("C:\\many-files") ? 0 : 8;
}

void mainCRTStartup(void) {
    ExitProcess((unsigned)test());
}
