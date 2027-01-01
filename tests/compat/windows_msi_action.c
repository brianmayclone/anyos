// SPDX-License-Identifier: MIT
// Opt-in probe only. Use a disposable guest and a trusted C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport) __stdcall
IMPORT unsigned MsiOpenPackageW(const Unit *, unsigned *);
IMPORT unsigned MsiDoActionW(unsigned, const Unit *);
#ifdef _M_IX86
IMPORT unsigned MsiDoActionA(unsigned, const char *);
#endif
IMPORT unsigned MsiCloseHandle(unsigned);
IMPORT unsigned MsiSetPropertyW(unsigned, const Unit *, const Unit *);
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
#ifdef WXE_MSI_PRIVILEGE
    // Compare both identity properties before and after an attempted override.
    // The guest harness checks the result against the account used to boot.
    const Unit *names[] = {L"AdminUser", L"Privileged"};
    unsigned elevated = 0;
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i < 2; ++i) {
            Unit value[2] = {9, 9};
            unsigned n = 2;
            if (MsiGetPropertyW(package, names[i], value, &n) ||
                n > 1 || value[n] || (n && value[0] != '1'))
                ExitProcess(60);
            if (!i && !pass) elevated = n;
            if (n != elevated) ExitProcess(61);
        }
        if (MsiDoActionW(package, L"LaunchConditions") != (elevated ? 0u : 1603u))
            ExitProcess(62 + pass);
        if (!pass)
            for (unsigned i = 0; i < 2; ++i)
                if (MsiSetPropertyW(package, names[i], elevated ? L"" : L"1"))
                    ExitProcess(64);
    }
    if (MsiCloseHandle(package)) ExitProcess(65);
    ExitProcess(elevated ? 0 : 42);
#endif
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
#ifdef VERIFY_FLAG
    if (MsiDoActionW(package, L"LaunchConditions") != 1603)
        ExitProcess(17);
#endif
    if (MsiSetPropertyW(package, L"Seed", L"3"))
        ExitProcess(16);
#ifdef VERIFY_FLAG
    if (MsiDoActionW(package, L"LaunchConditions") ||
        MsiDoActionW(package, L"FindRelatedProducts") ||
        MsiDoActionW(package, L"MigrateFeatureStates") ||
        MsiDoActionW(package, L"IsolateComponents") ||
        MsiDoActionW(package, L"ValidateProductID"))
        ExitProcess(18);
    if (MsiSetPropertyW(package, L"ProductID", L"existing") ||
        MsiDoActionW(package, L"ValidateProductID"))
        ExitProcess(19);
    Unit source[260];
    unsigned source_len = 260;
    if (MsiDoActionW(package, L"ResolveSource") ||
        MsiGetPropertyW(package, L"SourceDir", source, &source_len) ||
        source_len != 3 || source[0] != 'C' || source[1] != ':' || source[2] != 92)
        ExitProcess(22);
    if (MsiDoActionW(package, L"FileCost") != 1603)
        ExitProcess(20);
    for (unsigned i = 0; i < 2; ++i) {
        Unit ready[2];
        unsigned capacity = 2;
        if (MsiDoActionW(package, L"CostInitialize") ||
            MsiGetPropertyW(package, L"CostingComplete", ready, &capacity) ||
            capacity != 1 || ready[0] != '0' || MsiDoActionW(package, L"FileCost"))
            ExitProcess(21);
    }
#endif
#if defined(_M_IX86) && defined(VERIFY_FLAG)
    status = MsiDoActionA(package, "SetFlag");
#else
    status = MsiDoActionW(package, ACTION);
#endif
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
#ifdef CHECK_SEARCH
    status = MsiDoActionW(package, L"AppSearch");
    if (status)
        ExitProcess(status);
#endif
#ifdef CHECK_BOOLEAN
    Unit checked[8];
    unsigned n_checked = 8;
    if (MsiGetPropertyW(package, CHECK_BOOLEAN, checked, &n_checked) || n_checked != 1 ||
        (checked[0] != '0' && checked[0] != '1'))
        ExitProcess(17);
#endif
    if (MsiCloseHandle(package) || MsiDoActionW(package, ACTION) != 6)
        ExitProcess(13);
    ExitProcess(0);
}
