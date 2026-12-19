// SPDX-License-Identifier: MIT
// Opt-in probe only. Use a disposable guest and a trusted C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiOpenPackageW(const Unit *, unsigned *);
IMPORT unsigned MsiDoActionW(unsigned, const Unit *);
IMPORT unsigned MsiCloseHandle(unsigned);
IMPORT unsigned MsiGetPropertyW(unsigned, const Unit *, Unit *, unsigned *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
#ifndef PACKAGE
#define PACKAGE L"C:\\probe.msi"
#endif
#ifndef ACTION
#define ACTION L"SetFlag"
#define VERIFY_FLAG
#endif
void mainCRTStartup(void) {
    unsigned package;
    unsigned status = MsiOpenPackageW(PACKAGE, &package);
    if (status)
        ExitProcess(status);
    if (MsiDoActionW(package, L"NoSuchAction") != 50)
        ExitProcess(10);
    status = MsiDoActionW(package, ACTION);
    if (status)
        ExitProcess(status);
#ifdef VERIFY_FLAG
    Unit text[8];
    unsigned n = 8;
    if (MsiGetPropertyW(package, L"Flag", text, &n) || n != 1 || text[0] != '7')
        ExitProcess(11);
    if (MsiDoActionW(package, L"CancelAction") != 1602)
        ExitProcess(12);
#endif
    if (MsiCloseHandle(package) || MsiDoActionW(package, ACTION) != 6)
        ExitProcess(13);
    ExitProcess(0);
}
