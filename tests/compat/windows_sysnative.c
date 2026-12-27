// SPDX-License-Identifier: MIT
// C:\Windows\Sysnative exists for 32-bit programs only. Files open through it,
// while GetFullPathNameW keeps the name. Exit code 0, or the number of the line.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uintptr_t Handle;
API(Handle) CreateFileW(const wchar_t *, unsigned, unsigned, void *, unsigned, unsigned, Handle);
API(int) ReadFile(Handle, void *, unsigned, unsigned *, void *);
API(int) WriteFile(Handle, const void *, unsigned, unsigned *, void *);
API(int) CloseHandle(Handle);
API(int) DeleteFileW(const wchar_t *);
API(unsigned) GetFileAttributesW(const wchar_t *);
API(unsigned) GetFullPathNameW(const wchar_t *, unsigned, wchar_t *, wchar_t **);
API(int) lstrcmpW(const wchar_t *, const wchar_t *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static const wchar_t name[] = L"C:\\Windows\\Sysnative\\wxe-alias.tmp";

void mainCRTStartup(void) {
    wchar_t full[80], *file;
    CHECK(GetFullPathNameW(L"C:/Windows/system32/../Sysnative\\wxe-alias.tmp", 80, full, &file) == sizeof name / 2 - 1);
    CHECK(!lstrcmpW(full, name) && !lstrcmpW(file, L"wxe-alias.tmp"));
    Handle h = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
#ifdef _WIN64
    CHECK(h == (Handle)-1 && GetFileAttributesW(L"C:\\Windows\\Sysnative") == ~0u);
#else
    unsigned n;
    char text[8];
    CHECK(h != (Handle)-1 && WriteFile(h, "native", 6, &n, 0) && n == 6 && CloseHandle(h));
    CHECK(GetFileAttributesW(name) != ~0u);
    h = CreateFileW(name, 0x80000000, 1, 0, 3, 0, 0);
    CHECK(h != (Handle)-1 && ReadFile(h, text, 8, &n, 0) && n == 6 && text[5] == 'e' && CloseHandle(h));
    CHECK(DeleteFileW(name) && GetFileAttributesW(name) == ~0u);
#endif
    ExitProcess(0);
}
