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
#define PROPERTY_ACTION L"SetFolder"
#define PROPERTY_NAME L"TestFolder"
#define PROPERTY_EXPECTED L"C:\\Program Files (x86)\\Example"
#endif
void mainCRTStartup(void) {
    unsigned package;
    unsigned status = MsiOpenPackageW(PACKAGE, &package);
    if (status)
        ExitProcess(status);
    if (MsiDoActionW(package, L"NoSuchAction") != 50)
        ExitProcess(10);
#ifdef PROPERTY_ACTION
    Unit path[260];
    unsigned count = 260;
    const Unit *expected = PROPERTY_EXPECTED;
    if (MsiDoActionW(package, PROPERTY_ACTION) ||
        MsiGetPropertyW(package, PROPERTY_NAME, path, &count))
        ExitProcess(14);
    for (unsigned i = 0; i <= count; ++i)
        if (path[i] != expected[i])
            ExitProcess(15);
#endif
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
