// SPDX-License-Identifier: MIT
// Build windows_msi_features.wxs with hello.txt, second.txt and shared.txt.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT int MsiQueryFeatureStateW(const Unit *, const Unit *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#define PRODUCT L"{72EA19D2-8A74-46C9-BDE8-AB876113ADB1}"
#define BASE L"C:\\Program Files (x86)\\MsiFeatures"
#define MSI L"C:\\multi.msi"
static void check(const Unit *properties, int main, int extra, unsigned stage) {
    unsigned result = MsiInstallProductW(MSI, properties);
    if (result)
        ExitProcess(result);
    if ((GetFileAttributesW(BASE L"\\hello.txt") != UINT32_MAX) != main)
        ExitProcess(stage + 1);
    int optional_file = extra;
#ifdef WXE_CONDITIONAL_MSI
    // The feature remains installed, but this component has a false condition.
    optional_file = 0;
#endif
    if ((GetFileAttributesW(BASE L"\\second.txt") != UINT32_MAX) != optional_file)
        ExitProcess(stage + 2);
    if (GetFileAttributesW(BASE L"\\shared.txt") == UINT32_MAX)
        ExitProcess(stage + 3);
    if (MsiQueryFeatureStateW(PRODUCT, L"Main") != (main ? 3 : 2))
        ExitProcess(stage + 4);
    if (MsiQueryFeatureStateW(PRODUCT, L"Extra") != (extra ? 3 : 2))
        ExitProcess(stage + 5);
    if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL"))
        ExitProcess(stage + 6);
    if (GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(stage + 7);
}
#ifdef WXE_APPSEARCH
IMPORT long RegCreateKeyExW(uintptr_t, const Unit *, unsigned, void *, unsigned, unsigned, void *,
                            uintptr_t *, unsigned *);
IMPORT long RegSetValueExW(uintptr_t, const Unit *, unsigned, unsigned, const void *, unsigned);
IMPORT long RegCloseKey(uintptr_t);
static void prepare(unsigned view, unsigned value) {
    uintptr_t h;
    if (RegCreateKeyExW(0x80000002u, L"SOFTWARE\\anyOSMsiSearch", 0, 0, 0, 7 | view, 0, &h, 0) ||
        RegSetValueExW(h, L"Value", 0, 4, &value, sizeof(value)) ||
        RegSetValueExW(h, L"FilePath", 0, 1, MSI, sizeof(MSI)) || RegCloseKey(h))
        ExitProcess(2);
}
#endif
void mainCRTStartup(void) {
#ifdef WXE_APPSEARCH
    prepare(0x200, 32);
    prepare(0x100, 64);
#endif
    if (GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(1);
    check(0, 1, 0, 10);
    check(L"ADDLOCAL=Extra", 0, 1, 20);
    check(L"ADDLOCAL=ALL", 1, 1, 30);
    ExitProcess(0);
}
