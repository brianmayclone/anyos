// SPDX-License-Identifier: MIT
// newdev.dll gives the INF of a setup to Device Manager and never claims that a
// driver was installed. With the argument "open" it hands over a real package,
// else only what is refused is tried. Exit code 0, or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
#define API(t) __declspec(dllimport) t __stdcall
API(int) DiInstallDriverW(uintptr_t, const W *, U, int *);
API(int) DiInstallDriverA(uintptr_t, const char *, U, int *);
API(int) UpdateDriverForPlugAndPlayDevicesW(uintptr_t, const W *, const W *, U, int *);
API(int) UpdateDriverForPlugAndPlayDevicesA(uintptr_t, const char *, const char *, U, int *);
API(U) GetLastError(void);
API(const W *) GetCommandLineW(void);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define FAILS(call, error) CHECK(!(call) && GetLastError() == (error))

void start(void) {
    int restart = 1;
    const W *line = GetCommandLineW();
    U n = 0;
    while (line[n]) ++n;
    FAILS(DiInstallDriverW(0, 0, 0, &restart), 87);
    CHECK(!restart);
    FAILS(DiInstallDriverW(0, L"C:\\Users\\Public\\missing.inf", 0, 0), 2);
    FAILS(DiInstallDriverA(0, "C:\\Users\\Public\\missing.inf", 2, 0), 2);
    FAILS(DiInstallDriverW(0, L"C:\\Windows\\System32\\kernel32.dll", 0, 0), 87);
    FAILS(DiInstallDriverW(0, L"C:\\Windows\\x.inf", 0x80, 0), 1004);
    FAILS(UpdateDriverForPlugAndPlayDevicesW(0, 0, L"C:\\Users\\Public\\missing.inf", 0, 0), 87);
    FAILS(UpdateDriverForPlugAndPlayDevicesW(0, L"PCI\\VEN_1AF4", L"C:\\Users\\Public\\missing.inf", 1, 0), 2);
    FAILS(UpdateDriverForPlugAndPlayDevicesA(0, "PCI\\VEN_1AF4", "C:\\Users\\Public\\missing.inf", 8, 0), 1004);
    if (n > 4 && line[n - 4] == 'o' && line[n - 3] == 'p' && line[n - 2] == 'e' && line[n - 1] == 'n') {
        restart = 1;
        FAILS(DiInstallDriverW(0, L"C:\\Users\\Public\\gfx\\viogpudo.inf", 0, &restart), 1223);
        CHECK(!restart);
    }
    ExitProcess(0);
}
