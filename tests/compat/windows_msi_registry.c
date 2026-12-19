// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT unsigned GetFileAttributesW(const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT long RegCreateKeyExW(uintptr_t, const Unit *, unsigned, void *, unsigned, unsigned, void *,
                            uintptr_t *, unsigned *);
IMPORT long RegSetValueExW(uintptr_t, const Unit *, unsigned, unsigned, const void *, unsigned);
IMPORT long RegQueryValueExW(uintptr_t, const Unit *, unsigned *, unsigned *, void *, unsigned *);
IMPORT long RegDeleteValueW(uintptr_t, const Unit *);
IMPORT long RegCloseKey(uintptr_t);
#define PRODUCT L"{72EA19D2-8A74-46C9-BDE8-AB876113ADB1}"
#define BASE L"C:\\Program Files (x86)\\MsiFeatures"
#define MSI L"C:\\multi.msi"

static uintptr_t key;
static unsigned version;
static int check(const Unit *name, unsigned type, const void *expected, unsigned n) {
    unsigned char data[256];
    unsigned kind = 0, size = sizeof(data);
    long status = RegQueryValueExW(key, name, 0, &kind, data, &size);
    if (!type)
        return status == 2;
    if (status || kind != type || size != n)
        return 0;
    for (unsigned i = 0; i < size; i++)
        if (data[i] != ((const unsigned char *)expected)[i])
            return 0;
    return 1;
}
static void edit(unsigned value) {
    version = value;
    if (RegSetValueExW(key, L"Version", 0, 4, &value, 4))
        ExitProcess(3);
}
static int clean(void) {
    return GetFileAttributesW(BASE) == UINT32_MAX && check(L"Path", 0, 0, 0) && check(L"Main", 0, 0, 0);
}
void mainCRTStartup(void) {
    if (RegCreateKeyExW(0x80000001u, L"SOFTWARE\\anyOSMsiTest", 0, 0, 0, 7, 0, &key, 0) ||
        !clean() || !check(L"Version", 0, 0, 0))
        ExitProcess(1);
    edit(99);
    if (MsiInstallProductW(MSI, 0) != 1603 || !clean() || !check(L"Version", 4, &version, 4))
        ExitProcess(4);
    if (RegDeleteValueW(key, L"Version"))
        ExitProcess(5);
    static const Unit file[] = BASE L"\\shared.txt";
    for (unsigned main = 0; main <= 1; main++) {
        const Unit *features = main ? L"ADDLOCAL=ALL" : L"ADDLOCAL=Extra";
        unsigned code = MsiInstallProductW(MSI, features);
        if (code)
            ExitProcess(code);
        version = 42;
        if (!check(L"Version", 4, &version, 4) || !check(L"Path", 1, file, sizeof(file)) ||
            !check(L"Main", main ? 3 : 0, "\xfe\x09", 2))
            ExitProcess(6);
        if (MsiInstallProductW(MSI, features) ||
            MsiInstallProductW(MSI, main ? L"ADDLOCAL=Extra" : L"ADDLOCAL=ALL") != 1638)
            ExitProcess(9);
        edit(77);
        if (MsiInstallProductW(MSI, features) != 1603 || !check(L"Version", 4, &version, 4))
            ExitProcess(10);
        if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL") != 1603 ||
            !check(L"Version", 4, &version, 4) || !check(L"Path", 1, file, sizeof(file)) ||
            GetFileAttributesW(file) == UINT32_MAX)
            ExitProcess(7);
        edit(42);
        if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL") ||
            !clean() || !check(L"Version", 0, 0, 0))
            ExitProcess(8);
    }
    ExitProcess(RegCloseKey(key));
}
