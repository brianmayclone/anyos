// SPDX-License-Identifier: MIT
// Imports of msi.dll by number must reach the function of that number.
typedef unsigned short W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned LoadLibraryA(const char *);
API void *GetProcAddress(unsigned, const char *);
API unsigned MsiRemovePatchesW(const W *, const W *, unsigned, const W *);
API unsigned MsiOpenPackageExW(const W *, unsigned, unsigned *);
API unsigned MsiSourceListClearAllW(const W *, const W *, unsigned);
API int MsiLocateComponentA(const char *, char *, unsigned *);
API unsigned MsiSourceListGetInfoW(const W *, const W *, unsigned, unsigned, const W *, W *, unsigned *);

void mainCRTStartup(void) {
    unsigned msi = LoadLibraryA("msi.dll");
    if (!msi) ExitProcess(10);
    void *remove = GetProcAddress(msi, "MsiRemovePatchesW"), *record = GetProcAddress(msi, "MsiSetExternalUIRecord");
    if (!remove || !record || remove == record) ExitProcess(11);
    if (GetProcAddress(msi, (const char *)238) != remove || (void *)MsiRemovePatchesW != remove) ExitProcess(12);
    if (GetProcAddress(msi, (const char *)281) != record) ExitProcess(13);
    const W *patch = L"C:\\none.msp", *product = L"{00112233-4455-6677-8899-AABBCCDDEEFF}";
    if (MsiRemovePatchesW(0, product, 2, 0) != 87 || MsiRemovePatchesW(patch, 0, 2, 0) != 87 ||
        MsiRemovePatchesW(patch, product, 1, 0) != 87) ExitProcess(14);
    if (MsiRemovePatchesW(patch, product, 2, 0) != 1605) ExitProcess(15); // unknown product
    static const struct { unsigned number; const char *name; } more[] = {
        {19, "MsiDatabaseApplyTransformW"}, {32, "MsiDatabaseOpenViewW"}, {89, "MsiLocateComponentA"}, {92, "MsiOpenDatabaseW"}, {114, "MsiRecordDataSize"},
        {209, "MsiSourceListClearAllW"}, {232, "MsiOpenPackageExW"}, {266, "MsiSourceListGetInfoW"},
    };
    for (unsigned i = 0; i < sizeof more / sizeof *more; ++i) {
        void *f = GetProcAddress(msi, more[i].name);
        if (!f || GetProcAddress(msi, (const char *)more[i].number) != f) ExitProcess(20 + i);
    }
    unsigned package = 5, size = 0;
    if (MsiOpenPackageExW(L"C:\\none.msi", 2, &package) != 87 || MsiOpenPackageExW(0, 1, &package) != 87 ||
        !MsiOpenPackageExW(L"C:\\none.msi", 1, &package) || package) ExitProcess(30);
    if (MsiSourceListClearAllW(product, 0, 1) != 87 || MsiSourceListClearAllW(product, 0, 0) != 1605) ExitProcess(31);
    if (MsiSourceListGetInfoW(product, 0, 4, 0, L"PackageName", 0, &size) != 1605 ||
        MsiSourceListGetInfoW(product, 0, 3, 0, L"PackageName", 0, &size) != 87) ExitProcess(32);
    if ((void *)MsiLocateComponentA != GetProcAddress(msi, (const char *)89) ||
        MsiLocateComponentA("{00112233}", 0, 0) != -2 || MsiLocateComponentA("{00112233-4455-6677-8899-AABBCCDDEEFF}", 0, 0) != -1) ExitProcess(33);
    ExitProcess(0);
}
