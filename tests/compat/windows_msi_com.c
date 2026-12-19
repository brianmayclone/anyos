// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiInstallProductW(const Unit *, const Unit *);
IMPORT unsigned MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT long RegOpenKeyExW(uintptr_t, const Unit *, unsigned, unsigned, uintptr_t *);
IMPORT long RegQueryValueExW(uintptr_t, const Unit *, unsigned *, unsigned *, void *, unsigned *);
IMPORT long RegCloseKey(uintptr_t);
#define PRODUCT L"{72EA19D2-8A74-46C9-BDE8-AB876113ADB1}"
#define BASE L"C:\\Program Files (x86)\\MsiFeatures"
#define CLSID L"{6F44CA92-F202-41A1-B406-D4EA740815DC}"
#define CLASS L"Software\\Classes\\CLSID\\" CLSID
#define OTHER L"Software\\Classes\\CLSID\\{4AFDB780-0B71-4F60-975D-144892B02E58}"
#define PROG L"Software\\Classes\\AnyMsi.Probe"
static int check(const Unit *path, const Unit *name, const Unit *expected) {
    Unit data[256];
    uintptr_t h;
    unsigned kind = 0, size = sizeof(data);
    long status = RegOpenKeyExW(0x80000001u, path, 0, 0x201, &h);
    if (status)
        return !expected && status == 2;
    status = RegQueryValueExW(h, name, 0, &kind, data, &size);
    RegCloseKey(h);
    if (!expected)
        return status == 2;
    if (status || kind != 1)
        return 0;
    for (unsigned i = 0; i < size / 2; i++) {
        if (data[i] != expected[i])
            return 0;
        if (!data[i])
            return size == (i + 1) * 2;
    }
    return 0;
}
static int verify(int main, int extra) {
    return check(CLASS, L"AppID", main ? L"{65100C51-4A4D-47DD-B4FC-8D2560F4E36D}" : 0) &&
           check(CLASS L"\\LocalServer32", L"", main ? L"\"" BASE L"\\hello.txt\"" : 0) &&
           check(CLASS L"\\ProgID", L"", main ? L"AnyMsi.Probe.1" : 0) &&
           check(CLASS L"\\VersionIndependentProgID", L"", main ? L"AnyMsi.Probe" : 0) &&
           check(PROG L"\\CurVer", L"", main ? L"AnyMsi.Probe.1" : 0) &&
           check(PROG L".1\\CLSID", L"", main ? CLSID : 0) &&
           check(OTHER L"\\InprocServer32", L"", extra ? BASE L"\\second.txt" : 0);
}
void mainCRTStartup(void) {
    for (int i = 0; i < 3; i++) {
        unsigned code = MsiInstallProductW(L"C:\\multi.msi",
            i == 0 ? L"ADDLOCAL=Main" : i == 1 ? L"ADDLOCAL=Extra" : L"ADDLOCAL=ALL");
        if (code)
            ExitProcess(code);
        if (!verify(i != 1, i != 0))
            ExitProcess(10 + i);
        if (MsiConfigureProductExW(PRODUCT, 0, 2, L"REMOVE=ALL") || !verify(0, 0))
            ExitProcess(20 + i);
    }
    ExitProcess(0);
}
