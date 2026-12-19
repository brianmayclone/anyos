// SPDX-License-Identifier: MIT
// Use a disposable guest. Supply windows_msi_payload.wxs compiled to C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT unsigned MsiGetProductInfoW(const Unit *, const Unit *, Unit *, unsigned *);
IMPORT int MsiLocateComponentW(const Unit *, Unit *, unsigned *);
IMPORT int MsiQueryFeatureStateW(const Unit *, const Unit *);
IMPORT int MsiQueryProductStateW(const Unit *);
IMPORT unsigned MsiSetInternalUI(unsigned, uintptr_t *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#define PRODUCT L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"
#define FILE L"C:\\Program Files (x86)\\MsiDemo\\hello.txt"
#define MSI L"C:\\probe.msi"
void mainCRTStartup(void) {
    uintptr_t owner = 42;
    if (MsiSetInternalUI(2, &owner) != 1 || owner != 0 ||
        MsiSetInternalUI(0, &owner) != 2 || owner != 42 || MsiSetInternalUI(1, 0) != 2)
        ExitProcess(11);
    if (MsiQueryProductStateW(PRODUCT) != -1) ExitProcess(12);
    if (MsiLocateComponentW(PRODUCT, 0, 0) != -1) ExitProcess(13);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(1);
    if (MsiInstallProductW(MSI, L"UNSUPPORTED=1") != 1639) ExitProcess(2);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(3);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(4);
    unsigned result = MsiInstallProductW(MSI, 0);
    if (result) ExitProcess(result);
    if (GetFileAttributesW(FILE) == UINT32_MAX) ExitProcess(6);
    if (MsiQueryProductStateW(PRODUCT) != 5) ExitProcess(14);
    if (MsiQueryFeatureStateW(PRODUCT, L"Main") != 3 ||
        MsiQueryFeatureStateW(PRODUCT, L"NoSuchFeature") != -1) ExitProcess(15);
    Unit value[256];
    unsigned n = 256;
    if (MsiGetProductInfoW(PRODUCT, L"LocalPackage", value, &n) ||
        GetFileAttributesW(value) == UINT32_MAX) ExitProcess(16);
    n = 256;
    if (MsiGetProductInfoW(PRODUCT, L"InstalledProductName", value, &n) || n != 14)
        ExitProcess(17);
    for (unsigned i=0; i<=n; ++i) if (value[i] != L"anyOS MSI Demo"[i]) ExitProcess(18);
    if (MsiInstallProductW(MSI, 0) != 1638) ExitProcess(7);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL")) ExitProcess(8);
    if (GetFileAttributesW(FILE) != UINT32_MAX) ExitProcess(9);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, 0) != 1605) ExitProcess(10);
    if (MsiQueryProductStateW(PRODUCT) != -1) ExitProcess(19);
    ExitProcess(0);
}
