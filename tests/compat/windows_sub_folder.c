// SPDX-License-Identifier: MIT
// SHGetFolderPathAndSubDir names, checks and creates the folder where a program
// such as Geany keeps its settings. The exit code is the line of the failed
// check. PE32 and PE32+.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API U __stdcall GetFileAttributesW(const W *);
API int __stdcall RemoveDirectoryW(const W *);
API U __stdcall SHGetFolderPathW(H, U, H, U, W *);
API U __stdcall SHGetFolderPathAndSubDirW(H, U, H, U, const W *, W *);
API U __stdcall SHGetFolderPathAndSubDirA(H, U, H, U, const char *, char *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { APPDATA = 0x1a, CREATE = 0x8000, DONT_VERIFY = 0x4000 };
#define MISSING 0x80070003u

static int joined(const W *path, const W *root, const W *below) {
    while (*root) if (*path++ != *root++) return 0;
    if (*path++ != '\\') return 0;
    while (*below) if (*path++ != *below++) return 0;
    return !*path;
}
void __stdcall start(void) {
    static W root[260], path[260], longest[300];
    static char narrow[260];
    CHECK(!SHGetFolderPathW(0, APPDATA | CREATE, 0, 0, root));
    CHECK(SHGetFolderPathAndSubDirW(0, APPDATA, 0, 0, L"wxe-test\\deeper", path) == MISSING && !path[0]);
    CHECK(!SHGetFolderPathAndSubDirW(0, APPDATA | DONT_VERIFY, 0, 0, L"wxe-test\\deeper", path));
    CHECK(joined(path, root, L"wxe-test\\deeper") && GetFileAttributesW(path) == ~0u);
    CHECK(!SHGetFolderPathAndSubDirW(0, APPDATA | CREATE, 0, 0, L"wxe-test\\deeper", path));
    CHECK(joined(path, root, L"wxe-test\\deeper") && GetFileAttributesW(path) & 16);
    CHECK(!SHGetFolderPathAndSubDirA(0, APPDATA, 0, 0, "wxe-test\\deeper", narrow));
    for (U i = 0; i < 260 && (narrow[i] || path[i]); ++i) CHECK((W)narrow[i] == path[i]);
    CHECK(RemoveDirectoryW(path));
    CHECK(!SHGetFolderPathAndSubDirW(0, APPDATA, 0, 0, L"wxe-test", path) && RemoveDirectoryW(path));
    CHECK(!SHGetFolderPathAndSubDirW(0, APPDATA, 0, 0, 0, path));
    for (U i = 0; i < 260 && (root[i] || path[i]); ++i) CHECK(root[i] == path[i]);
    for (U i = 0; i < 299; ++i) longest[i] = 'a';
    CHECK(SHGetFolderPathAndSubDirW(0, APPDATA | CREATE, 0, 0, longest, path) >> 31 && !path[0]);
    ExitProcess(0);
}
