// SPDX-License-Identifier: MIT
// PE32 filesystem API set. Run from a writable directory. Exit zero or the failed line.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I U __stdcall GetCurrentDirectoryW(U, W *);
I int _splitpath_s(const char *, char *, U, char *, U, char *, U, char *, U);
I int _access_s(const char *, int);
I int _waccess_s(const W *, int);
I int _wmkdir(const W *);
I int _wchdir(const W *);
I int _wrmdir(const W *);

static void split(void) {
    const char *path = "C:/d.e\\ab.c.x";
    char drive[3], dir[6], name[5], ext[3];
    CHECK(!_splitpath_s(path, drive, 3, dir, 6, name, 5, ext, 3));
    CHECK(drive[0] == 'C' && drive[1] == ':' && !drive[2]);
    CHECK(dir[0] == '/' && dir[1] == 'd' && dir[2] == '.' && dir[3] == 'e' && dir[4] == '\\' && !dir[5]);
    CHECK(name[0] == 'a' && name[1] == 'b' && name[2] == '.' && name[3] == 'c' && !name[4]);
    CHECK(ext[0] == '.' && ext[1] == 'x' && !ext[2]);
    for (U i = 0; i < 4; ++i) {
        drive[0] = dir[0] = name[0] = ext[0] = '?';
        CHECK(_splitpath_s(path, drive, 3-(i==0), dir, 6-(i==1), name, 5-(i==2), ext, 3-(i==3)) == 34);
        CHECK(!drive[0] && !dir[0] && !name[0] && !ext[0]);
    }
    CHECK(!_splitpath_s("a.b/file", 0, 0, 0, 0, name, 5, ext, 3));
    CHECK(name[0] == 'f' && name[3] == 'e' && !name[4] && !ext[0]);
    CHECK(_splitpath_s("a", 0, 1, 0, 0, name, 5, 0, 0) == 22 && !name[0]);
}

void mainCRTStartup(void) {
    split();
    static const char narrow[] = "crt-path32.tmp";
    static const W folder[] = L"crt-path32.tmp";
    W original[260], current[260];
    U n = GetCurrentDirectoryW(260, original);
    CHECK(n && n < 260);
    CHECK(_access_s(narrow, 0) == 2 && _waccess_s(folder, 0) == 2);
    CHECK(!_wmkdir(folder));
    CHECK(!_access_s(narrow, 0) && !_waccess_s(folder, 6));
    CHECK(_access_s(narrow, 1) == 22 && _waccess_s(folder, 8) == 22);
    CHECK(!_wchdir(folder));
    U m = GetCurrentDirectoryW(260, current);
    int missing = _wchdir(folder);
    CHECK(!_wchdir(original));
    CHECK(m > n && m < 260 && missing == -1);
    CHECK(GetCurrentDirectoryW(260, current) == n);
    for (U i = 0; i <= n; ++i) CHECK(current[i] == original[i]);
    CHECK(!_wrmdir(folder));
    CHECK(_access_s(narrow, 4) == 2 && _waccess_s(folder, 0) == 2);
    CHECK(_wchdir(folder) == -1 && _wrmdir(folder) == -1);
    ExitProcess(0);
}
