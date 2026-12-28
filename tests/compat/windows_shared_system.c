// SPDX-License-Identifier: MIT
// HKLM\SYSTEM is one key for programs with 32 and 64 bits, HKLM\SOFTWARE is
// not. Runs in both widths. Exits with 0 or a step number.
typedef __UINTPTR_TYPE__ H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API int __stdcall RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API int __stdcall RegOpenKeyExW(H, const W *, U, U, H *);
API int __stdcall RegSetValueExW(H, const W *, U, U, const void *, U);
API int __stdcall RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API int __stdcall RegDeleteKeyExW(H, const W *, U, U);
API int __stdcall RegCloseKey(H);
enum { ALL = 0xf003f, IN64 = 0x100, IN32 = 0x200 };
#define MACHINE ((H)(__INTPTR_TYPE__)(int)0x80000002)

static U number(H key, const W *name) {
    U n = 0, size = 4;
    return RegQueryValueExW(key, name, 0, 0, &n, &size) ? 0 : n;
}
static void write(U step, U view, const W *path, U n) {
    H key;
    if (RegCreateKeyExW(MACHINE, path, 0, 0, 0, ALL | view, 0, &key, 0)) ExitProcess(step);
    if (RegSetValueExW(key, L"number", 0, 4, &n, 4)) ExitProcess(step + 1);
    RegCloseKey(key);
}
static U read(U view, const W *path) {
    H key;
    if (RegOpenKeyExW(MACHINE, path, 0, 0x20019 | view, &key)) return 0;
    U n = number(key, L"number");
    RegCloseKey(key);
    return n;
}
void start(void) {
    static const W shared[] = L"SYSTEM\\CurrentControlSet\\Control\\anyOS test", own[] = L"SOFTWARE\\anyOS test";
    H system, key;
    write(1, IN32, shared, 32);
    if (read(IN64, shared) != 32 || read(0, shared) != 32) ExitProcess(3);
    write(4, IN64, shared, 64);
    if (read(IN32, shared) != 64 || read(0, shared) != 64) ExitProcess(6);
    // A key that is open already, and a view given for what is below
    for (U view = IN64; view <= IN32; view += IN32 - IN64)
        for (U below = 0; below <= IN32; below += IN64) {
            if (RegOpenKeyExW(MACHINE, L"System", 0, 0x20019 | view, &system)) ExitProcess(7);
            if (RegOpenKeyExW(system, L"CurrentControlSet\\Control\\anyOS test", 0, 0x20019 | below, &key)) ExitProcess(8);
            if (number(key, L"number") != 64) ExitProcess(9);
            RegCloseKey(key);
            RegCloseKey(system);
        }
    write(10, IN32, own, 32);
    write(12, IN64, own, 64);
    if (read(IN32, own) != 32 || read(IN64, own) != 64 || read(0, own) != 8 * sizeof(H)) ExitProcess(14);
    if (RegDeleteKeyExW(MACHINE, shared, IN32, 0)) ExitProcess(15);
    if (read(IN64, shared) || RegDeleteKeyExW(MACHINE, shared, IN64, 0) != 2) ExitProcess(16);
    if (RegDeleteKeyExW(MACHINE, own, IN32, 0) || RegDeleteKeyExW(MACHINE, own, IN64, 0)) ExitProcess(17);
    ExitProcess(0);
}
