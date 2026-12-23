// SPDX-License-Identifier: MIT
// Original probe: SHELL32 file operations, window menus, OEM text and privileges.
typedef unsigned int U; typedef unsigned short W;
#define API __declspec(dllimport)
#define STD __stdcall
#pragma pack(push, 1)
typedef struct { U owner, action; const char *from, *to; W flags; int aborted; U mappings; const char *title; } Op;
#pragma pack(pop)
typedef struct { U size, mask, owner; const char *verb, *file, *args, *dir; int show; U instance, list, cls, key, hot, icon, process; } Exec;
API int STD SHFileOperationA(Op *);
API int STD SHCreateDirectoryExA(U, const char *, void *);
API int STD ShellExecuteExA(Exec *);
API U STD CreateMenu(void);
API int STD DestroyMenu(U), SetMenu(U, U);
API U STD GetMenu(U), CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, void *);
API int STD DestroyWindow(U), CharToOemA(const char *, char *), OemToCharA(const char *, char *);
API U STD GetACP(void);
API int STD CharToOemBuffA(const char *, char *, U);
API U STD CreateFileA(const char *, U, U, void *, U, U, U), GetFileAttributesA(const char *), GetLastError(void);
API int STD SetFileAttributesA(const char *, U), WriteFile(U, const void *, U, U *, void *), CloseHandle(U);
API U STD GetFileSize(U, U *), GetCurrentProcess(void), WaitForSingleObject(U, U), GetModuleFileNameA(U, char *, U);
API const char *STD GetCommandLineA(void);
API void STD ExitProcess(U);
API int STD OpenProcessToken(U, U, U *), LookupPrivilegeValueA(const char *, const char *, U *);
API int STD AdjustTokenPrivileges(U, int, void *, U, void *, U *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define ROOT "C:\\shell32probe"
static int there(const char *p) { return GetFileAttributesA(p) != ~0u; }
static void put(const char *p, const char *text, U n) {
    U h = CreateFileA(p, 0x40000000, 0, 0, 2, 0x80, 0), done;
    CHECK(h != ~0u && WriteFile(h, text, n, &done, 0) && done == n && CloseHandle(h));
}
static U size(const char *p) {
    U h = CreateFileA(p, 0x80000000, 1, 0, 3, 0, 0), n;
    if (h == ~0u) return ~0u;
    n = GetFileSize(h, 0);
    CloseHandle(h);
    return n;
}
static int run(U action, const char *from, const char *to, U flags) {
    Op op = {0, action, from, to, (W)(flags | 0x14), 7, 7, 0};
    int e = SHFileOperationA(&op);
    CHECK(!op.aborted);
    return e;
}
void mainCRTStartup(void) {
    char self[300], text[8];
    for (const char *p = GetCommandLineA(); *p; ++p)
        if (p[0] == '@' && p[1] == 'c') ExitProcess(23);
    if (there(ROOT)) CHECK(!run(3, ROOT "\0", 0, 0));
    CHECK(!SHCreateDirectoryExA(0, ROOT "\\a\\b\\c", 0) && SHCreateDirectoryExA(0, ROOT "\\a\\b\\c", 0) == 183);
    CHECK(SHCreateDirectoryExA(0, "relative", 0) == 161);
    put(ROOT "\\a\\one.txt", "1", 1); put(ROOT "\\a\\two.dat", "22", 2); put(ROOT "\\a\\b\\c\\deep.txt", "333", 3);
    // Copy a tree to a new name, then into an existing directory.
    CHECK(!run(2, ROOT "\\a\0", ROOT "\\copy\0", 0) && size(ROOT "\\copy\\b\\c\\deep.txt") == 3 && size(ROOT "\\a\\two.dat") == 2);
    CHECK(!run(2, ROOT "\\a\\one.txt\0" ROOT "\\a\\two.dat\0", ROOT "\\copy\\b\0", 0) && size(ROOT "\\copy\\b\\two.dat") == 2);
    // One target per source, a pattern, and replacing without a question.
    CHECK(!run(2, ROOT "\\a\\one.txt\0" ROOT "\\a\\two.dat\0", ROOT "\\x1\0" ROOT "\\x2\0", 1) && size(ROOT "\\x1") == 1 && size(ROOT "\\x2") == 2);
    CHECK(!run(2, ROOT "\\a\\*.dat\0", ROOT "\\pattern\0", 0) && there(ROOT "\\pattern\\two.dat") && !there(ROOT "\\pattern\\one.txt"));
    CHECK(!run(2, ROOT "\\a\\two.dat\0", ROOT "\\x1\0", 0) && size(ROOT "\\x1") == 2);
    CHECK(!run(4, ROOT "\\x1\0", ROOT "\\renamed\0", 0) && !there(ROOT "\\x1") && there(ROOT "\\renamed"));
    CHECK(!run(1, ROOT "\\copy\0", ROOT "\\pattern\0", 0) && !there(ROOT "\\copy") && size(ROOT "\\pattern\\copy\\b\\c\\deep.txt") == 3);
    CHECK(run(2, ROOT "\\a\0", ROOT "\\a\\b\\inside\0", 0) && !there(ROOT "\\a\\b\\inside"));
    CHECK(run(3, ROOT "\\missing\0", 0, 0) == 2 && run(9, ROOT "\0", 0, 0) == 87);
    // Delete: a pattern with a read-only file, then the whole tree.
    CHECK(SetFileAttributesA(ROOT "\\a\\one.txt", 1));
    CHECK(!run(3, ROOT "\\a\\*.*\0", 0, 0x80) && !there(ROOT "\\a\\one.txt") && !there(ROOT "\\a\\two.dat") && there(ROOT "\\a\\b"));
    CHECK(!run(3, ROOT "\0", 0, 0) && !there(ROOT));

    // Installers ask for a network drive check, local files need none.
    CHECK(GetModuleFileNameA(0, self, 300));
    Exec e = {sizeof e, 0x5c0, 0, 0, self, "@c", 0, 1, 0, 0, 0, 0, 0, 0, 0};
    CHECK(ShellExecuteExA(&e) && e.instance > 32 && e.process && !WaitForSingleObject(e.process, 10000) && CloseHandle(e.process));

    U h = CreateWindowExA(0, "STATIC", "menu", 0xcf0000, 0, 0, 200, 100, 0, 0, 0, 0), menu = CreateMenu();
    CHECK(h && menu && !GetMenu(h) && SetMenu(h, menu) && GetMenu(h) == menu);
    CHECK(!SetMenu(h, 0x1234) && GetLastError() == 1401 && !SetMenu(0x1234, menu) && GetLastError() == 1400);
    CHECK(SetMenu(h, 0) && !GetMenu(h) && DestroyMenu(menu));
    U child = CreateWindowExA(0, "STATIC", "", 0x40000000, 0, 0, 10, 10, h, 1, 0, 0);
    CHECK(child && !SetMenu(child, 0) && DestroyWindow(h));

    // The probe has no manifest, its ANSI page is 1252 or UTF-8.
    int utf8 = GetACP() == 65001;
    CHECK(CharToOemA(utf8 ? "a\xc3\xa4" : "a\xe4", text) && text[0] == 'a' && (unsigned char)text[1] == 0x84 && !text[2]);
    CHECK(OemToCharA(text, text) && (unsigned char)text[1] == (utf8 ? '?' : 0xe4) && CharToOemBuffA(utf8 ? "!" : "\xfc!", text, 1) && (unsigned char)text[0] == (utf8 ? '!' : 0x81));

    U token, state[4] = {1, 0, 0, 2};
    CHECK(LookupPrivilegeValueA(0, "SeShutdownPrivilege", state + 1) && state[1] == 19 && !state[2]);
    CHECK(!LookupPrivilegeValueA(0, "SeNothing", state + 1) && GetLastError() == 1313);
    CHECK(OpenProcessToken(GetCurrentProcess(), 0x28, &token) && AdjustTokenPrivileges(token, 0, state, 0, 0, 0));
    CHECK(GetLastError() == 1300);
    CHECK(CloseHandle(token));
    ExitProcess(0);
}
