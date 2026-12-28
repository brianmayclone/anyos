// SPDX-License-Identifier: MIT
// An ordinary user changes nothing in HKLM\SYSTEM, whichever view is asked
// for and wherever the handle comes from. "make" and "clean" prepare the key
// as an administrator. Exits with 0 or a step number.
typedef __UINTPTR_TYPE__ H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API const W *__stdcall GetCommandLineW(void);
API int __stdcall RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
API int __stdcall RegOpenKeyExW(H, const W *, U, U, H *);
API int __stdcall RegSetValueExW(H, const W *, U, U, const void *, U);
API int __stdcall RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API int __stdcall RegDeleteKeyExW(H, const W *, U, U);
API int __stdcall RegCloseKey(H);
enum { ALL = 0xf003f, WRITE = 0x20006, READ = 0x20019, DENIED = 5 };
#define MACHINE ((H)(__INTPTR_TYPE__)(int)0x80000002)
static const W key[] = L"SYSTEM\\CurrentControlSet\\Services\\anyOS test";
static const W below[] = L"SYSTEM\\CurrentControlSet\\Services\\anyOS test\\new";
static const W other[] = L"SYSTEM\\CurrentControlSet\\Services\\anyOS other";
static U step;

static void refused(int error) {
    ++step;
    if (error != DENIED) ExitProcess(step);
}
static U number(H root, const W *path, U view) {
    H h;
    U n = 0, size = 4;
    if (RegOpenKeyExW(root, path, 0, READ | view, &h)) return 0;
    if (RegQueryValueExW(h, L"number", 0, 0, &n, &size)) n = 0;
    RegCloseKey(h);
    return n;
}
static void attempts(H root, unsigned skip, U view) {
    H h;
    refused(RegCreateKeyExW(root, below + skip, 0, 0, 0, ALL | view, 0, &h, 0));
    refused(RegCreateKeyExW(root, below + skip, 0, 0, 0, READ | view, 0, &h, 0));
    refused(RegCreateKeyExW(root, other + skip, 0, 0, 0, ALL | view, 0, &h, 0));
    refused(RegOpenKeyExW(root, key + skip, 0, WRITE | view, &h));
    refused(RegDeleteKeyExW(root, key + skip, view, 0));
    ++step;
    if (number(root, key + skip, view) != 7) ExitProcess(step);
    // A handle for reading does not write.
    ++step;
    if (RegOpenKeyExW(root, key + skip, 0, READ | view, &h)) ExitProcess(step);
    U n = 8;
    refused(RegSetValueExW(h, L"number", 0, 4, &n, 4));
    RegCloseKey(h);
}
void start(void) {
    static const U views[] = {0, 0x100, 0x200};
    const W *line = GetCommandLineW();
    unsigned end = 0;
    while (line[end]) ++end;
    H h;
    if (end && line[end - 1] == 'e') { // make
        U n = 7;
        if (RegCreateKeyExW(MACHINE, key, 0, 0, 0, ALL | 0x200, 0, &h, 0) || RegSetValueExW(h, L"number", 0, 4, &n, 4)) ExitProcess(200);
        ExitProcess(0);
    }
    if (end && line[end - 1] == 'n') // clean
        ExitProcess(number(MACHINE, key, 0) != 7 ? 201 : RegDeleteKeyExW(MACHINE, key, 0x100, 0) ? 202 : 0);
    for (unsigned a = 0; a < 3; ++a) {
        attempts(MACHINE, 0, views[a]);
        for (unsigned b = 0; b < 3; ++b) {
            // From above SYSTEM, and from SYSTEM itself
            if (RegOpenKeyExW(MACHINE, 0, 0, READ | views[a], &h)) ExitProcess(203);
            attempts(h, 0, views[b]);
            RegCloseKey(h);
            if (RegOpenKeyExW(MACHINE, L"SYSTEM", 0, READ | views[a], &h)) ExitProcess(204);
            attempts(h, 7, views[b]);
            RegCloseKey(h);
        }
    }
    ExitProcess(0);
}
