// SPDX-License-Identifier: MIT
// A package can name a function that its DLL does not export. The action fails,
// unless it carries Continue (64), which passes over it. The package has a DLL
// of each width, and programs of both widths can run both.
#define I __declspec(dllimport)
typedef unsigned u32;
typedef __UINTPTR_TYPE__ P;
#ifdef DLL
I u32 __stdcall MsiSetPropertyW(u32, const unsigned short *, const unsigned short *);
__declspec(dllexport) u32 __stdcall Present(u32 session) {
    MsiSetPropertyW(session, L"SEEN", sizeof(void *) == 4 ? L"1" : L"2");
    return 1603;
}
int __stdcall _DllMainCRTStartup(void *module, u32 reason, void *reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
I u32 __stdcall MsiSetPropertyW(u32, const unsigned short *, const unsigned short *);
I void __stdcall ExitProcess(u32);
I u32 __stdcall MsiSetInternalUI(u32, P *);
I u32 __stdcall MsiOpenPackageW(const unsigned short *, u32 *);
I u32 __stdcall MsiDoActionW(u32, const unsigned short *);
I u32 __stdcall MsiGetPropertyW(u32, const unsigned short *, unsigned short *, u32 *);
I u32 __stdcall MsiCloseHandle(u32);
void mainCRTStartup(void) {
    u32 session = 0, n = 4;
    unsigned short seen[4];
    MsiSetInternalUI(2, 0);
    if (MsiOpenPackageW(L"C:\\entry.msi", &session)) ExitProcess(1);
    if (MsiDoActionW(session, L"Fails32") != 1603) ExitProcess(2);
    if (MsiDoActionW(session, L"FailsAndGoesOn32")) ExitProcess(3);
    if (MsiGetPropertyW(session, L"SEEN", seen, &n) || n != 1 || seen[0] != '1') ExitProcess(4);
    if (MsiDoActionW(session, L"Missing32") != 1603) ExitProcess(5);
    if (MsiDoActionW(session, L"MissingAndGoesOn32")) ExitProcess(6);
    if (MsiDoActionW(session, L"Fails64") != 1603) ExitProcess(12);
    if (MsiDoActionW(session, L"FailsAndGoesOn64")) ExitProcess(13);
    n = 4;
    if (MsiGetPropertyW(session, L"SEEN", seen, &n) || n != 1 || seen[0] != '2') ExitProcess(14);
    if (MsiDoActionW(session, L"Missing64") != 1603) ExitProcess(15);
    if (MsiDoActionW(session, L"MissingAndGoesOn64")) ExitProcess(16);
    // NoImpersonate and HideTarget change nothing outside the script.
    if (MsiSetPropertyW(session, L"SEEN", L"0")) ExitProcess(17);
    if (MsiDoActionW(session, L"Marked32")) ExitProcess(18);
    n = 4;
    if (MsiGetPropertyW(session, L"SEEN", seen, &n) || n != 1 || seen[0] != '1') ExitProcess(19);
    if (MsiDoActionW(session, L"Marked64")) ExitProcess(20);
    n = 4;
    if (MsiGetPropertyW(session, L"SEEN", seen, &n) || n != 1 || seen[0] != '2') ExitProcess(21);
    if (MsiCloseHandle(session)) ExitProcess(7);
    ExitProcess(0);
}
#endif
