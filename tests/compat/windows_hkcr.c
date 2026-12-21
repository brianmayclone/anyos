// SPDX-License-Identifier: MIT
// PE32 regression for MSI registrations and legacy COM clients. Use a
// disposable guest with permission to create machine registry keys.
// MinGW: i686-w64-mingw32-gcc -Os -ffreestanding -nostdlib -Wl,-e,_mainCRTStartup
//        windows_hkcr.c -ladvapi32 -lkernel32 -o hkcr.exe
#include <stdint.h>
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API long __stdcall RegOpenKeyExW(H, const W *, unsigned, unsigned, H *);
API long __stdcall RegOpenKeyExA(H, const char *, unsigned, unsigned, H *);
API long __stdcall RegCreateKeyExW(H, const W *, unsigned, W *, unsigned, unsigned, void *, H *, unsigned *);
API long __stdcall RegSetValueExW(H, const W *, unsigned, unsigned, const void *, unsigned);
API long __stdcall RegQueryValueExW(H, const W *, unsigned *, unsigned *, void *, unsigned *);
API long __stdcall RegDeleteValueW(H, const W *);
API long __stdcall RegDeleteKeyExW(H, const W *, unsigned, unsigned);
API long __stdcall RegCloseKey(H);
API __declspec(noreturn) void __stdcall ExitProcess(unsigned);

#define CR ((H)0x80000000u)
#define CU ((H)0x80000001u)
#define LM ((H)0x80000002u)
#define CLS "CLSID\\{2187236A-A476-407F-ACD6-C668BB359D2C}"
#define PHYSICAL L"Software\\Classes\\" CLS
#define DIRECT L"WXE.HkcrTest.4E1499C1"
enum { READ = 0x20019, VIEW32 = 0x200, VIEW64 = 0x100, DENIED = 5 };

// Do not write to, or clean up, a key owned by someone else.
static void create(H root, const W *name, unsigned view, unsigned value, unsigned step) {
    H key;
    unsigned disposition = 0;
    if (RegCreateKeyExW(root, name, 0, 0, 0, 3 | view, 0, &key, &disposition) ||
        disposition != 1 || RegSetValueExW(key, 0, 0, 4, &value, sizeof value) ||
        RegCloseKey(key))
        ExitProcess(step);
}
static void check(H key, unsigned value, unsigned step) {
    unsigned type = 0, got = 0, size = sizeof got;
    if (RegQueryValueExW(key, 0, 0, &type, &got, &size) || type != 4 ||
        size != sizeof got || got != value)
        ExitProcess(step);
}
static void expect_class(unsigned view, unsigned value, unsigned step) {
    H key;
    if (RegOpenKeyExW(CR, L"" CLS, 0, READ | view, &key))
        ExitProcess(step);
    check(key, value, step);
    if (RegCloseKey(key)) ExitProcess(step);
}
static void missing(unsigned view, unsigned step) {
    H key = 0;
    long err = RegOpenKeyExW(CR, L"" CLS, 0, READ | view, &key);
    if ((err != 2 && err != 3) || key) ExitProcess(step);
}

void mainCRTStartup(void) {
    H key, sub;
    unsigned changed = 9;
    missing(VIEW32, 1);
    missing(VIEW64, 2);
    create(LM, PHYSICAL, VIEW32, 32, 3);
    create(LM, PHYSICAL L"\\LocalServer32", VIEW32, 123, 4);
    missing(VIEW64, 5);
    create(LM, PHYSICAL, VIEW64, 64, 6);
    expect_class(VIEW32, 32, 7);
    expect_class(VIEW64, 64, 8);

    // Reproduce the ANSI open followed by a relative subkey lookup.
    if (RegOpenKeyExA(CR, CLS, 0, READ, &key)) ExitProcess(9);
    check(key, 32, 10);
    if (RegOpenKeyExW(key, L"LocalServer32", 0, READ, &sub)) ExitProcess(11);
    check(sub, 123, 12);
    if (RegCloseKey(sub) ||
        RegSetValueExW(key, 0, 0, 4, &changed, sizeof changed) != DENIED ||
        RegDeleteValueW(key, 0) != DENIED ||
        RegCreateKeyExW(key, L"Unexpected", 0, 0, 0, 3, 0, &sub, 0) != DENIED)
        ExitProcess(13);
    check(key, 32, 14);
    if (RegCloseKey(key)) ExitProcess(15);

    create(CU, PHYSICAL, VIEW32, 1, 16);
    expect_class(VIEW32, 1, 17);
    if (RegDeleteKeyExW(CU, PHYSICAL, VIEW32, 0)) ExitProcess(18);
    expect_class(VIEW32, 32, 19);
    create(CR, DIRECT, 0, 42, 20);
    if (RegOpenKeyExW(CR, DIRECT, 0, READ, &key)) ExitProcess(21);
    check(key, 42, 22);
    if (RegCloseKey(key) || RegDeleteKeyExW(CR, DIRECT, 0, 0)) ExitProcess(23);
    if (RegDeleteKeyExW(LM, PHYSICAL L"\\LocalServer32", VIEW32, 0) ||
        RegDeleteKeyExW(LM, PHYSICAL, VIEW32, 0) ||
        RegDeleteKeyExW(LM, PHYSICAL, VIEW64, 0))
        ExitProcess(24);
    missing(VIEW32, 25);
    missing(VIEW64, 26);
    ExitProcess(0);
}
