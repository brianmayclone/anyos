// SPDX-License-Identifier: MIT
// Imports of msi.dll by number must reach the function of that number.
typedef unsigned short W;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(unsigned);
API unsigned LoadLibraryA(const char *);
API void *GetProcAddress(unsigned, const char *);
API unsigned MsiRemovePatchesW(const W *, const W *, unsigned, const W *);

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
    ExitProcess(0);
}
