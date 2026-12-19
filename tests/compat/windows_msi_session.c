// SPDX-License-Identifier: MIT
// Put a package with a ProductName at C:\Session.msi.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t W;
#define API __declspec(dllimport) unsigned __stdcall
API MsiOpenPackageW(const W *, unsigned *);
API MsiGetActiveDatabase(unsigned);
API MsiGetPropertyW(unsigned, const W *, W *, unsigned *);
API MsiSetPropertyW(unsigned, const W *, const W *);
API MsiCloseHandle(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#ifdef WXE_PROBE_ACTION
API WXE_PROBE_ACTION(unsigned);
#endif
void mainCRTStartup(void) {
    unsigned package, db, n = 0;
    unsigned status = MsiOpenPackageW(L"C:\\Session.msi", &package);
    if (status)
        ExitProcess(status);
    W text[256];
    db = MsiGetActiveDatabase(package);
    if (!db || MsiGetActiveDatabase(db))
        ExitProcess(1);
    if (MsiGetPropertyW(package, L"ProductName", text, &n) != 234 || n == 0 || n >= 256)
        ExitProcess(2);
    ++n;
    if (MsiGetPropertyW(package, L"ProductName", text, &n) || !text[0] || text[n] != 0)
        ExitProcess(3);
    n = 256;
    if (MsiSetPropertyW(package, L"Flag", L"\u03a9") ||
        MsiGetPropertyW(package, L"Flag", text, &n) || n != 1 || text[0] != 0x3a9 || text[1])
        ExitProcess(4);
    if (MsiGetPropertyW(package, L"FLAG", text, &n) || n || text[0])
        ExitProcess(5);
    n = 256;
    if (MsiSetPropertyW(package, L"ProductName", NULL) ||
        MsiGetPropertyW(package, L"ProductName", text, &n) || n || text[0])
        ExitProcess(6);
#ifdef WXE_PROBE_ACTION
    n = 256;
    if (MsiSetPropertyW(package, WXE_PROBE_PROPERTY, NULL) ||
        MsiGetPropertyW(package, WXE_PROBE_PROPERTY, text, &n) || n)
        ExitProcess(12);
    if (WXE_PROBE_ACTION(package))
        ExitProcess(13);
    n = 256;
    if (MsiGetPropertyW(package, WXE_PROBE_PROPERTY, text, &n) ||
        n != 1 || (text[0] != '0' && text[0] != '1'))
        ExitProcess(14);
#endif
    if (MsiCloseHandle(package) || MsiGetActiveDatabase(package) ||
        MsiSetPropertyW(package, L"Flag", L"1") != 6 ||
        MsiCloseHandle(package) != 6 || MsiCloseHandle(db))
        ExitProcess(7);
    ExitProcess(0);
}
