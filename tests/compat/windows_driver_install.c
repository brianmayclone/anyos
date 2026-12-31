// SPDX-License-Identifier: MIT
// newdev.dll of setup programs. Without an argument only what is refused is tried.
// "1" gives a signed package to an approved setup, and it is stored without a
// question. "2" does so with a changed one. "3" is for a program without approval,
// which gets no answer but "cancelled". "4" looks for the running package in the
// registry. Exit code 0, or the failed line.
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
API(int) RegGetValueW(uintptr_t, const W *, const W *, U, U *, void *, U *);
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
    W last = n ? line[n - 1] : 0;
    restart = 1;
    if (last == '1') {
        CHECK(DiInstallDriverW(0, L"C:\\Users\\Public\\gfx\\viogpudo.inf", 0, &restart));
        CHECK(!restart);
        CHECK(UpdateDriverForPlugAndPlayDevicesA(0, "PCI\\VEN_1AF4&DEV_1050", "C:\\Users\\Public\\gfx\\viogpudo.inf", 0, 0));
    } else if (last == '2') {
        FAILS(DiInstallDriverW(0, L"C:\\Users\\Public\\bad\\viogpudo.inf", 0, &restart), 0x800b0100u);
        CHECK(!restart);
    } else if (last == '3') {
        FAILS(DiInstallDriverW(0, L"C:\\Users\\Public\\gfx\\viogpudo.inf", 0, &restart), 1223);
        CHECK(!restart);
    } else if (last == '4') {
        static W key[] = L"SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0000";
        static W text[128];
        W *digit = key + sizeof key / 2 - 2;
        U size, found = 0;
        for (*digit = '0'; *digit <= '9' && !found; ++*digit) {
            size = sizeof text;
            found = !RegGetValueW(0x80000002u, key, L"InfPath", 2, 0, text, &size) && text[0] == 'v' && text[1] == 'i';
        }
        CHECK(found);
        --*digit;
        size = sizeof text;
        CHECK(!RegGetValueW(0x80000002u, key, L"DriverVersion", 2, 0, text, &size) && size > 8);
    }
    ExitProcess(0);
}
