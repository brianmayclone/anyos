// SPDX-License-Identifier: MIT
// A missing file and a missing folder are different errors: programs create
// the folder after ERROR_PATH_NOT_FOUND. The exit code is the failed check.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
API(uintptr_t) CreateFileW(const wchar_t *, uint32_t, uint32_t, void *, uint32_t, uint32_t, uintptr_t);
API(int) CreateDirectoryW(const wchar_t *, void *);
API(int) RemoveDirectoryW(const wchar_t *);
API(int) DeleteFileW(const wchar_t *);
API(int) CloseHandle(uintptr_t);
API(uint32_t) GetLastError(void);
API(void) ExitProcess(uint32_t);
#define FOLDER L"C:\\Windows\\Temp\\wxe-missing"
static uint32_t open_error(const wchar_t *path, uint32_t access, uint32_t mode) {
    uintptr_t h = CreateFileW(path, access, 0, NULL, mode, 0x80, 0);
    if (h == (uintptr_t)-1) return GetLastError();
    CloseHandle(h);
    return 0;
}
#define CHECK(x) do { ++check; if (!(x)) ExitProcess(check); } while (0)
void start(void) {
    uint32_t check = 0;
    enum { READ = 0x80000000u, WRITE = 0x40000000, NEW = 1, ALWAYS = 2, EXISTING = 3, OPEN_ALWAYS = 4 };
    DeleteFileW(FOLDER L"\\file");
    RemoveDirectoryW(FOLDER);
    CHECK(open_error(FOLDER, READ, EXISTING) == 2);
    CHECK(open_error(FOLDER L"\\file", READ, EXISTING) == 3);
    CHECK(open_error(FOLDER L"\\file", WRITE, NEW) == 3);
    CHECK(open_error(FOLDER L"\\file", WRITE, ALWAYS) == 3);
    CHECK(open_error(FOLDER L"\\file", WRITE, OPEN_ALWAYS) == 3);
    CHECK(open_error(FOLDER L"\\deep\\file", READ, EXISTING) == 3);
    CHECK(CreateDirectoryW(FOLDER, NULL));
    CHECK(open_error(FOLDER L"\\file", READ, EXISTING) == 2);
    CHECK(open_error(FOLDER L"\\deep\\file", WRITE, ALWAYS) == 3);
    CHECK(open_error(FOLDER L"\\file", WRITE, ALWAYS) == 0);
    CHECK(open_error(FOLDER L"\\file", WRITE, NEW) == 80);
    CHECK(DeleteFileW(FOLDER L"\\file"));
    CHECK(RemoveDirectoryW(FOLDER));
    ExitProcess(0);
}
