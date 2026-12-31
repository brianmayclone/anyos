// SPDX-License-Identifier: MIT
// C:\Users\Public\own.msi is a package for the current user. An account without
// administrator rights installs, finds, repeats and removes it, and nothing of
// it is outside of the profile. "keep" leaves it installed, "absent" checks that
// another account does not have it. "machine" installs it for everybody, which
// needs an administrator, and "beside" is for an ordinary account after that.
// Exit code 0, or the failed line.
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
#ifdef DLL
__declspec(dllexport) U __stdcall Fail(U session) { return session ? 1603 : 1; }
int __stdcall _DllMainCRTStartup(void *module, U reason, void *reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
#define API(t) __declspec(dllimport) t __stdcall
API(U) MsiInstallProductW(const W *, const W *);
API(U) MsiConfigureProductExW(const W *, int, int, const W *);
API(int) MsiQueryProductStateW(const W *);
API(U) MsiGetProductInfoExW(const W *, const W *, U, const W *, W *, U *);
API(U) MsiGetProductInfoW(const W *, const W *, W *, U *);
API(U) MsiSetInternalUI(U, void *);
API(U) GetFileAttributesW(const W *);
API(U) ExpandEnvironmentStringsW(const W *, W *, U);
API(const W *) GetCommandLineW(void);
API(int) RegGetValueW(P, const W *, const W *, U, U *, void *, U *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define CODE L"{9EAFB0C1-1122-4334-9556-778899AABBCC}"
#define PACKAGE L"C:\\Users\\Public\\own.msi"
enum { USER = 2, MACHINE = 4 };

static int there(const W *path) {
    W full[260];
    U n = ExpandEnvironmentStringsW(path, full, 260);
    return n && n < 260 && GetFileAttributesW(full) != ~0u;
}
static int registered(void) {
    W dir[260];
    U size = sizeof dir;
    return !RegGetValueW((P)(int)0x80000001, L"Software\\anyOS Own", L"Folder", 2, 0, dir, &size);
}
static int files(void);
static U context(void) {
    W text[8];
    for (U kind = USER; kind <= MACHINE; kind *= 2) {
        U size = 8;
        if (!MsiGetProductInfoExW(CODE, 0, kind, L"ProductName", text, &size) && size == 3) return kind;
    }
    return 0;
}
// An installation for everybody, and one of this account next to it. The search
// of a package finds the part of the other one in its own menu.
static void beside(void) {
    CHECK(MsiQueryProductStateW(CODE) == 5 && context() == MACHINE && !registered() && !files());
    CHECK(!MsiInstallProductW(L"C:\\Users\\Public\\seek.msi", L"ALLUSERS=\"\""));
    W path[260];
    U size = sizeof path;
    CHECK(!RegGetValueW((P)(int)0x80000001, L"Software\\anyOS Seek", L"Found", 2, 0, path, &size));
    CHECK(path[3] == 'P' && path[10] == 'D' && GetFileAttributesW(path) != ~0u);
    CHECK(!MsiConfigureProductExW(L"{B0C1D2E3-1122-4334-9556-778899AABBCC}", 0, 2, L""));
    CHECK(!MsiInstallProductW(PACKAGE, L"ALLUSERS=\"\"") && files() && context() == USER);
    CHECK(!MsiConfigureProductExW(CODE, 0, 2, L"") && !files() && !registered());
    CHECK(MsiQueryProductStateW(CODE) == 5 && context() == MACHINE);
    ExitProcess(0);
}
static int files(void) {
    return there(L"%LOCALAPPDATA%\\AnyOwn\\own.txt") &&
           there(L"%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs\\Any Own.lnk");
}

void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    W mode = 0, text[260];
    U size = 260;
    for (; *line; ++line)
        if (line[0] == ' ' && line[1]) mode = line[1];
    MsiSetInternalUI(2, 0);
    if (mode == 'm') ExitProcess(MsiInstallProductW(PACKAGE, L"ALLUSERS=1") || context() != MACHINE);
    if (mode == 'b') beside();
    if (mode == 'a') {
        CHECK(MsiQueryProductStateW(CODE) == -1 && !registered() && !files());
        ExitProcess(0);
    }
    CHECK(MsiQueryProductStateW(CODE) == -1 && !registered());
    // An error at the end leaves nothing behind.
    CHECK(MsiInstallProductW(PACKAGE, L"ALLUSERS=\"\" FAIL=1") == 1603);
    CHECK(!files() && !there(L"%LOCALAPPDATA%\\AnyOwn") && !registered() && MsiQueryProductStateW(CODE) == -1);
    // The value 2 leaves the choice to the rights of the account.
    CHECK(!MsiInstallProductW(PACKAGE, L"ALLUSERS=2") && files() && registered() && context() == USER);
    CHECK(!MsiConfigureProductExW(CODE, 0, 2, L"") && !files() && !registered());
    CHECK(!MsiInstallProductW(PACKAGE, L"ALLUSERS=\"\""));
    CHECK(files() && registered() && MsiQueryProductStateW(CODE) == 5);
    CHECK(!MsiGetProductInfoExW(CODE, 0, USER, L"ProductName", text, &size) && size == 3);
    size = 260;
    CHECK(MsiGetProductInfoExW(CODE, 0, MACHINE, L"ProductName", text, &size) == 1605);
    size = 260;
    CHECK(!MsiGetProductInfoW(CODE, L"LocalPackage", text, &size) && GetFileAttributesW(text) != ~0u);
    CHECK(text[3] == 'U' && GetFileAttributesW(L"C:\\Program Files (x86)\\MSI-9EAFB0C1-1122-4334-9556-778899AABBCC") == ~0u);
    CHECK(!MsiInstallProductW(PACKAGE, L"ALLUSERS=\"\"") && files());
    if (mode == 'k') ExitProcess(0);
    CHECK(!MsiConfigureProductExW(CODE, 0, 2, L""));
    CHECK(!files() && !registered() && MsiQueryProductStateW(CODE) == -1);
    CHECK(!there(L"%LOCALAPPDATA%\\AnyOwn") && there(L"%LOCALAPPDATA%\\Microsoft"));
    ExitProcess(0);
}
#endif
