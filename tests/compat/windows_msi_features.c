// SPDX-License-Identifier: MIT
// Build windows_msi_features.wxs with hello.txt, second.txt and shared.txt.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT int MsiQueryFeatureStateW(const Unit *, const Unit *);
IMPORT int MsiGetUserInfoW(const Unit *, Unit *, unsigned *, Unit *, unsigned *, Unit *, unsigned *);
IMPORT int MsiUseFeatureW(const Unit *, const Unit *);
IMPORT int MsiUseFeatureExW(const Unit *, const Unit *, unsigned, unsigned);
IMPORT unsigned GetFileAttributesW(const Unit *);
#ifdef WXE_DEFERRED_MARKERS
IMPORT int DeleteFileW(const Unit *);
static int expected_markers(int executed, int extra) {
    if ((GetFileAttributesW(L"C:\\probe.execute") != UINT32_MAX) != executed) return 0;
#ifdef WXE_DEFERRED_REMOVE_MARKER
    if (GetFileAttributesW(L"C:\\probe.remove") != UINT32_MAX) return 0;
#endif
#ifdef WXE_DEFERRED_FEATURE
    return (GetFileAttributesW(L"C:\\probe.extra") != UINT32_MAX) == (executed && extra) &&
           (GetFileAttributesW(L"C:\\probe.noextra") != UINT32_MAX) == (executed && !extra);
#else
    (void)extra;
    return 1;
#endif
}
#endif
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#define PRODUCT L"{72EA19D2-8A74-46C9-BDE8-AB876113ADB1}"
#define BASE L"C:\\Program Files (x86)\\MsiFeatures"
#ifdef WXE_MULTI_ROOT
#define SHARED_BASE L"C:\\Program Files\\MsiShared"
#else
#define SHARED_BASE BASE
#endif
#define MSI L"C:\\multi.msi"
#ifdef WXE_TARGET_NAMES
#define MAIN_FILE BASE L"\\Long target file name exceeding fifty four characters for this test.txt"
#else
#define MAIN_FILE BASE L"\\hello.txt"
#endif
#ifdef WXE_ASSEMBLY
#ifndef WXE_ASSEMBLY_NAME
#define WXE_ASSEMBLY_NAME L"AnyMsi.Probe"
#endif
IMPORT unsigned MsiProvideAssemblyW(const Unit *, const Unit *, int, unsigned, Unit *, unsigned *);
static int assembly(const Unit *context, const Unit *expected) {
    Unit path[260];
    unsigned n = 260;
    unsigned status = MsiProvideAssemblyW(WXE_ASSEMBLY_NAME L", Version=1.0.0.0, Culture=neutral",
                                           context, -1, 0, path, &n);
    if (!expected)
        return status == 2;
    if (status || n >= 260)
        return 0;
    for (unsigned i = 0; i <= n; ++i)
        if (path[i] != expected[i] || (!expected[i] && i != n))
            return 0;
    return path[n] == 0;
}
#endif
static void check(const Unit *properties, int main, int extra, unsigned stage) {
    unsigned result = MsiInstallProductW(MSI, properties);
    if (result)
        ExitProcess(result);
#ifdef WXE_DEFERRED_MARKERS
    if (!expected_markers(1, 1)) ExitProcess(99);
#endif
    if ((GetFileAttributesW(MAIN_FILE) != UINT32_MAX) != main)
        ExitProcess(stage + 1);
    // A negative expectation is advertised, with no private file on disk.
    Unit user[2] = {5, 6}, company = 7, serial = 8;
    unsigned chars = 2, org = 0, id = 1;
    if (MsiGetUserInfoW(PRODUCT, user, &chars, &company, &org, &serial, &id) != 0 ||
        chars || org || id || user[0] || user[1] != 6 || company != 7 || serial ||
        MsiGetUserInfoW(PRODUCT, user, 0, 0, 0, 0, 0) != -2)
        ExitProcess(201);
    int optional_file = extra > 0;
#ifdef WXE_CONDITIONAL_MSI
    // The feature remains installed, but this component has a false condition.
    optional_file = 0;
#endif
    if ((GetFileAttributesW(BASE L"\\second.txt") != UINT32_MAX) != optional_file)
        ExitProcess(stage + 2);
    if (GetFileAttributesW(SHARED_BASE L"\\shared.txt") == UINT32_MAX)
        ExitProcess(stage + 3);
    if (MsiQueryFeatureStateW(PRODUCT, L"Main") != (main ? 3 : 2) ||
        MsiUseFeatureExW(PRODUCT, L"Main", -2, 0) != (main ? 3 : 2) ||
        MsiUseFeatureW(PRODUCT, L"Main") != (main ? 3 : 2) ||
        MsiUseFeatureExW(PRODUCT, L"Main", -2, 1) != -2)
        ExitProcess(stage + 4);
    if (MsiUseFeatureW(PRODUCT, L"Extra") != (extra < 0 ? 1 : extra ? 3 : 2) ||
        MsiQueryFeatureStateW(PRODUCT, L"Extra") != (extra < 0 ? 1 : extra ? 3 : 2))
        ExitProcess(stage + 5);
#ifdef WXE_ASSEMBLY
    if (!assembly(0, main ? MAIN_FILE : 0) ||
        !assembly(BASE L"\\shared.txt", optional_file ? BASE L"\\second.txt" : 0))
        ExitProcess(stage + 8);
#endif
    if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL"))
        ExitProcess(stage + 6);
    if (GetFileAttributesW(BASE) != UINT32_MAX || GetFileAttributesW(SHARED_BASE) != UINT32_MAX)
        ExitProcess(stage + 7);
#ifdef WXE_ASSEMBLY
    if (!assembly(0, 0) || !assembly(BASE L"\\shared.txt", 0))
        ExitProcess(stage + 9);
#endif
}
#ifdef WXE_APPSEARCH
IMPORT unsigned MsiOpenPackageW(const Unit *, unsigned *);
IMPORT unsigned MsiDoActionW(unsigned, const Unit *);
IMPORT unsigned MsiGetPropertyW(unsigned, const Unit *, Unit *, unsigned *);
IMPORT unsigned MsiSetPropertyW(unsigned, const Unit *, const Unit *);
IMPORT unsigned MsiCloseHandle(unsigned);
static int property(unsigned package, const Unit *name, const Unit *expected) {
    Unit value[256];
    unsigned n = 256;
    if (MsiGetPropertyW(package, name, value, &n))
        return 0;
    for (unsigned i = 0; i <= n; ++i)
        if (value[i] != expected[i])
            return 0;
    return 1;
}
static void search(void) {
    unsigned package;
    if (MsiOpenPackageW(MSI, &package) ||
        MsiSetPropertyW(package, L"ABSENT", L"existing") ||
        MsiSetPropertyW(package, L"ProductName", 0) ||
        MsiDoActionW(package, L"AppSearch") ||
        !property(package, L"VIEW32", L"#32") || !property(package, L"VIEW64", L"#64") ||
        !property(package, L"ABSENT", L"existing") || !property(package, L"ProductName", L"") ||
        !property(package, L"WINFOUND", L"C:\\Windows\\") ||
        !property(package, L"SYSTEMFILE", L"C:\\Windows\\System32\\kernel32.dll") ||
        !property(package, L"UNBOUND", L"") ||
        !property(package, L"NOTHERE", L"") || !property(package, L"PARENTDIR", L"C:\\") ||
        MsiCloseHandle(package))
        ExitProcess(3);
}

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
    if (MsiUseFeatureW(L"invalid", L"Main") != -2 || MsiUseFeatureW(PRODUCT, 0) != -2 ||
        MsiUseFeatureW(PRODUCT, L"Main") != -1) ExitProcess(201);
    if (MsiGetUserInfoW(L"invalid", 0, 0, 0, 0, 0, 0) != -2 ||
        MsiGetUserInfoW(PRODUCT, 0, 0, 0, 0, 0, 0) != -1)
        ExitProcess(200);
#ifdef WXE_APPSEARCH
    prepare(0x200, 32);
    prepare(0x100, 64);
    search();
#endif
    if (GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(1);
#ifdef WXE_DEFERRED
#ifdef WXE_DEFERRED_MARKERS
    if (!expected_markers(0, 0)) ExitProcess(97);
#endif
#if defined(WXE_DEFERRED_FEATURE) && defined(WXE_DEFERRED_REMOVE_MARKER)
    // Enabling the independent DLL leaves two active calls at one position.
    if (MsiInstallProductW(MSI, L"SKIP_EXTRA=1") != 1620 ||
        GetFileAttributesW(BASE) != UINT32_MAX || !expected_markers(0, 0) ||
        GetFileAttributesW(L"C:\\probe.undo") != UINT32_MAX ||
        GetFileAttributesW(L"C:\\probe.commit") != UINT32_MAX) ExitProcess(100);
#endif
    unsigned status = MsiInstallProductW(MSI, L"PUBLIC_FLAG=1");
    if (status != 1602) ExitProcess(status ? status : 94);
    if (GetFileAttributesW(BASE) != UINT32_MAX ||
        GetFileAttributesW(L"C:\\probe.undo") == UINT32_MAX ||
        GetFileAttributesW(L"C:\\probe.commit") != UINT32_MAX) ExitProcess(95);
#ifdef WXE_DEFERRED_MARKERS
    // The successful transaction must create its own execute marker.
    if (!expected_markers(1, 0) || !DeleteFileW(L"C:\\probe.execute")) ExitProcess(98);
#ifdef WXE_DEFERRED_FEATURE
    if (!DeleteFileW(L"C:\\probe.noextra")) ExitProcess(98);
#endif
#endif
    check(L"PUBLIC_FLAG=0 ADDLOCAL=ALL", 1, 1, 10);
    if (GetFileAttributesW(L"C:\\probe.commit") == UINT32_MAX) ExitProcess(96);
#ifdef WXE_DEFERRED_MARKERS
    if (!expected_markers(1, 1)) ExitProcess(99);
#endif
    ExitProcess(0);
#endif
#ifdef WXE_SCHEDULED
#ifdef WXE_SCHEDULED_LAUNCH
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"BLOCK_LAUNCH=1") != 1603 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(82);
#elif defined(WXE_PRIVATE_STOP)
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"STOP_MODE=E") != 1602 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(87);
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"STOP_MODE=S") != 1603 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(88);
#elif defined(WXE_SCHEDULED_STOP)
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"BLOCK_ACTION=1") != 1603 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(83);
#elif defined(WXE_SCHEDULED_PRODUCT)
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"PIDKEY=UNVALIDATED") != 1603 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(84);
#endif
    if (MsiInstallProductW(L"C:\\CancelAction.msi", 0) != 1602 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(80);
    if (MsiInstallProductW(MSI, 0) != 1603 || GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(81);
#ifdef WXE_TEST_SCOPE
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"CHANGE_SCOPE=1") != 50 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(86);
#endif
#ifdef WXE_TEST_REMOVE_TIE
    if (MsiInstallProductW(L"C:\\CancelAction.msi", L"CHANGE_REMOVE=1") != 50 ||
        GetFileAttributesW(BASE) != UINT32_MAX)
        ExitProcess(85);
#endif
#ifdef WXE_SCHEDULED_CONDITION
    check(L"SKIP_VERIFY=1", 1, 0, 110);
#endif
#ifdef WXE_TEST_COSTED
    check(L"PUBLIC_FLAG=1", 1, 0, 100);
#endif
    check(L"PUBLIC_FLAG=1 ADDLOCAL=ALL", 1, 1, 90);
    ExitProcess(0);
#endif
#ifdef WXE_FEATURE_LEVEL
    check(0, 1, 1, 10);
    check(L"ADDLOCAL=Main", 1, 0, 40);
#else
    check(0, 1, 0, 10);
#endif
    check(L"ADDLOCAL=Extra", 0, 1, 20);
    check(L"ADDLOCAL=ALL", 1, 1, 30);
    if (MsiInstallProductW(MSI, L"ADDLOCAL=Main ADVERTISE=Unknown") != 1606)
        ExitProcess(50);
    if (MsiInstallProductW(MSI, L"ADVERTISE=Extra, TRANSFORMS=invalid") != 1639)
        ExitProcess(51);
#ifdef WXE_FEATURE_LEVEL
    // Extra has DisallowAdvertise, so a local request stays local.
    check(L"ADVERTISE=Extra ADDLOCAL=ALL", 1, 1, 60);
#else
    check(L"ADVERTISE=Extra ADDLOCAL=ALL", 1, -1, 60);
    check(L"ADDLOCAL=Main ADVERTISE=Extra", 1, -1, 70);
#endif
    ExitProcess(0);
}
