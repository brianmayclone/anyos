// SPDX-License-Identifier: MIT
// C:\inirb.msi brings a file and changes the same file as an INI file. If a late
// action fails, nothing of it may stay. Exit code 0, or the failed line.
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ P;
#define API(t) __declspec(dllimport) t __stdcall
#ifdef DLL
__declspec(dllexport) U __stdcall Fail(U session) { return session ? 1603 : 1; }
int __stdcall _DllMainCRTStartup(void *module, U reason, void *reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
API(U) MsiInstallProductW(const W *, const W *);
API(U) MsiConfigureProductExW(const W *, int, int, const W *);
API(U) MsiSetInternalUI(U, void *);
API(U) GetFileAttributesW(const W *);
API(U) GetPrivateProfileStringW(const W *, const W *, const W *, W *, U, const W *);
API(int) CreateDirectoryW(const W *, void *);
API(int) DeleteFileW(const W *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FILE L"C:\\inirb\\a.ini"

static int holds(const W *section, const W *key, W value) {
    W text[8];
    return GetPrivateProfileStringW(section, key, L"", text, 8, FILE) == 1 && text[0] == value;
}

void mainCRTStartup(void) {
    MsiSetInternalUI(2, 0);
    CreateDirectoryW(L"C:\\inirb", 0);
    DeleteFileW(FILE);
    CHECK(GetFileAttributesW(L"C:\\inirb") != ~0u && GetFileAttributesW(FILE) == ~0u);
    CHECK(MsiInstallProductW(L"C:\\inirb.msi", L"FAIL=1") == 1603);
    CHECK(GetFileAttributesW(FILE) == ~0u && GetFileAttributesW(L"C:\\inirb") != ~0u);
    CHECK(!MsiInstallProductW(L"C:\\inirb.msi", L""));
    CHECK(holds(L"base", L"x", '1') && holds(L"made", L"by", '2'));
    // The same package again finds everything in place, and a removal takes it.
    CHECK(!MsiInstallProductW(L"C:\\inirb.msi", L"") && holds(L"made", L"by", '2'));
    CHECK(!MsiConfigureProductExW(L"{7C8D9EAF-1122-4334-9556-778899AABBCC}", 0, 2, L""));
    CHECK(GetFileAttributesW(FILE) == ~0u && GetFileAttributesW(L"C:\\inirb") != ~0u);
    ExitProcess(0);
}
#endif
