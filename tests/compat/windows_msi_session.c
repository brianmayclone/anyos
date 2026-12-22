// SPDX-License-Identifier: MIT
// Put a package with a ProductName at C:\Session.msi.
#include <stdint.h>
#include <stddef.h>
typedef uint16_t W;
#define API __declspec(dllimport) unsigned __stdcall
API MsiOpenProductA(const char *, unsigned *);
API MsiOpenProductW(const W *, unsigned *);
API MsiOpenPackageW(const W *, unsigned *);
API MsiGetActiveDatabase(unsigned);
API MsiGetPropertyW(unsigned, const W *, W *, unsigned *);
API MsiSetPropertyW(unsigned, const W *, const W *);
API MsiCloseHandle(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#ifdef WXE_PROBE_ACTION
API WXE_PROBE_ACTION(unsigned);
#endif
typedef int (__stdcall *RecordHandler)(void *, unsigned, unsigned);
typedef int (__stdcall *TextHandler)(void *, unsigned, const W *);
API MsiSetExternalUIRecord(RecordHandler, unsigned, void *, RecordHandler *);
__declspec(dllimport) TextHandler __stdcall MsiSetExternalUIW(TextHandler, unsigned, void *);
API MsiCreateRecord(unsigned);
API MsiRecordSetInteger(unsigned, unsigned, int);
API MsiRecordGetInteger(unsigned, unsigned);
API MsiProcessMessage(unsigned, unsigned, unsigned);

static unsigned deliveries;
static int __stdcall on_record(void *context, unsigned kind, unsigned record) {
    if (context != &deliveries || kind != 0x04000001 || MsiRecordGetInteger(record, 1) != 17)
        ExitProcess(21);
    ++deliveries;
    if (deliveries == 1)
        return 2;
    RecordHandler previous;
    if (MsiSetExternalUIRecord(NULL, 0, NULL, &previous) || previous != on_record)
        ExitProcess(22);
    return 0;
}
static int __stdcall on_text(void *context, unsigned kind, const W *text) {
    if (context || kind != 0x04000001 || !text || !*text || deliveries != 2)
        ExitProcess(23);
    ++deliveries;
    return 6;
}
typedef int (__stdcall *AnsiHandler)(void *, unsigned, const char *);
__declspec(dllimport) AnsiHandler __stdcall MsiSetExternalUIA(AnsiHandler, unsigned, void *);
static int __stdcall on_ansi(void *context, unsigned kind, const char *text) {
    if (context != &deliveries || kind != 0x04000001 || !text || !text[0] || !text[1] ||
        MsiSetExternalUIA(NULL, 0, NULL) != on_ansi)
        ExitProcess(26);
    ++deliveries;
    return 7;
}

static void messages(unsigned package) {
    unsigned record = MsiCreateRecord(1);
    RecordHandler previous = on_record;
    if (!record || MsiRecordSetInteger(record, 1, 17) ||
        MsiSetExternalUIRecord(on_record, 0, NULL, &previous) || previous ||
        MsiSetExternalUIRecord(on_record, 16, &deliveries, &previous) || previous != on_record ||
        MsiSetExternalUIW(on_text, 16, NULL))
        ExitProcess(24);
    if (MsiProcessMessage(package, 0x04000001, package) != UINT32_MAX ||
        MsiProcessMessage(package, 0x03000000, record) || deliveries ||
        MsiProcessMessage(package, 0x04000001, record) != 2 || deliveries != 1 ||
        MsiProcessMessage(package, 0x04000001, record) != 6 || deliveries != 3 ||
        MsiSetExternalUIRecord(NULL, 0, NULL, NULL) ||
        MsiSetExternalUIW(NULL, 0, NULL) != on_text ||
        MsiSetExternalUIA(on_ansi, 16, &deliveries) ||
        MsiProcessMessage(package, 0x03000000, record) || deliveries != 3 ||
        MsiProcessMessage(package, 0x04000001, record) != 7 || deliveries != 4 ||
        MsiProcessMessage(package, 0x04000001, record) || MsiCloseHandle(record))
        ExitProcess(25);
}
API MsiGetProductInfoA(const char *, const char *, char *, unsigned *);
API MsiGetProductInfoW(const W *, const W *, W *, unsigned *);
__declspec(dllimport) int __stdcall MsiQueryProductStateA(const char *);
__declspec(dllimport) int __stdcall MsiQueryProductStateW(const W *);
#ifndef _WIN64
API LoadLibraryA(const char *);
API FreeLibrary(unsigned);
__declspec(dllimport) void *__stdcall GetProcAddress(unsigned, const char *);
#endif
static void product_info(void) {
#ifndef _WIN64
    unsigned dll = LoadLibraryA("msi.dll");
    if (!dll || GetProcAddress(dll, (const char *)112) != (void *)MsiQueryProductStateA ||
        GetProcAddress(dll, "MsiQueryProductStateA") != (void *)MsiQueryProductStateA ||
        GetProcAddress(dll, (const char *)113) != (void *)MsiQueryProductStateW ||
        !FreeLibrary(dll)) ExitProcess(35);
#endif
    W value[64];
    unsigned n = 64;
    const W *missing = L"{948A50A0-F8FF-41BE-B512-BB217101D335}";
    char text[64];
    unsigned session = 123;
    if (MsiOpenProductA("bad", &session) != 87 || session ||
        MsiOpenProductW(missing, NULL) != 87 ||
        MsiOpenProductW(missing, &session) != 1605 || session)
        ExitProcess(36);
    if (MsiQueryProductStateA(0) != -2 || MsiQueryProductStateA("bad") != -2 ||
        MsiQueryProductStateA("{948A50A0-F8FF-41BE-B512-BB217101D335}") != -1)
        ExitProcess(34);
    if (MsiGetProductInfoA("bad", "State", text, &n) != 87 ||
        MsiGetProductInfoA("{948A50A0-F8FF-41BE-B512-BB217101D335}", "State", text, &n) != 1605)
        ExitProcess(30);
    if (MsiGetProductInfoW(L"bad", L"State", value, &n) != 87 ||
        MsiQueryProductStateW(L"bad") != -2 ||
        MsiGetProductInfoW(missing, L"State", value, &n) != 1605 ||
        MsiQueryProductStateW(missing) != -1)
        ExitProcess(26);
#ifdef WXE_INSTALLED_MSI_DEMO
    // Run after installing windows_msi_payload.wxs in the same guest.
    const char *code = "{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}";
    n = 1;
    if (MsiGetProductInfoA(code, "InstalledProductName", text, &n) != 234 || n != 14)
        ExitProcess(31);
    n = sizeof(text);
    if (MsiGetProductInfoA(code, "InstalledProductName", text, &n) || n != 14)
        ExitProcess(32);
    for (unsigned i = 0; i <= n; ++i)
        if (text[i] != "anyOS MSI Demo"[i]) ExitProcess(33);
    const W *product = L"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}";
    n = 1;
    if (MsiOpenProductA(code, &session) || !session) ExitProcess(37);
    unsigned cap = 64;
    if (MsiGetPropertyW(session, L"Installed", value, &cap) || cap != 1 || value[0] != '1' ||
        MsiCloseHandle(session)) ExitProcess(38);
    cap = 64;
    if (MsiOpenProductW(product, &session) || !session ||
        MsiGetPropertyW(session, L"ProductName", value, &cap) || cap != 14 ||
        MsiCloseHandle(session)) ExitProcess(39);
    if (MsiQueryProductStateA(code) != 5 || MsiQueryProductStateW(product) != 5 ||
        MsiGetProductInfoW(product, L"InstalledProductName", value, &n) != 234 || n != 14)
        ExitProcess(27);
    n = 64;
    if (MsiGetProductInfoW(product, L"InstalledProductName", value, &n) || n != 14)
        ExitProcess(28);
    for (unsigned i = 0; i <= n; ++i)
        if (value[i] != L"anyOS MSI Demo"[i])
            ExitProcess(29);
#endif
}
void mainCRTStartup(void) {
#ifdef WXE_PROBE_DIFAT
    const W *bad[] = {L"C:\\game\\loop.msi", L"C:\\game\\duplicate.msi", L"C:\\game\\marker.msi"};
    for (unsigned i = 0; i < 3; ++i) {
        unsigned handle = 123;
        if (MsiOpenPackageW(bad[i], &handle) != 1620 || handle)
            ExitProcess(40 + i);
    }
#endif
    product_info();
    unsigned package, db, n = 0;
    unsigned status = MsiOpenPackageW(L"C:\\Session.msi", &package);
    if (status)
        ExitProcess(status);
    messages(package);
    W text[256];
    const W *folders[] = {L"SystemFolder", L"System64Folder", L"ProgramFiles64Folder",
                          L"CommonFiles64Folder"};
    const W *paths[] = {L"C:\\Windows\\SysWOW64\\", L"C:\\Windows\\System32\\",
                        L"C:\\Program Files\\", L"C:\\Program Files\\Common Files\\"};
    for (unsigned i = 0; i < 4; ++i) {
        unsigned size = 256;
        if (MsiGetPropertyW(package, folders[i], text, &size) || size >= 256)
            ExitProcess(92);
        for (unsigned j = 0; j <= size; ++j)
            if (text[j] != paths[i][j]) ExitProcess(93 + i);
    }
    const W *identity[] = {L"AdminUser", L"Privileged"};
    for (unsigned i = 0; i < 2; ++i) {
        unsigned size = 256;
        if (MsiGetPropertyW(package, identity[i], text, &size) ||
            size > 1 || (size && text[0] != '1') || text[size])
            ExitProcess(90);
        unsigned expected = size;
        size = 256;
        if (MsiSetPropertyW(package, identity[i], expected ? L"" : L"1") ||
            MsiGetPropertyW(package, identity[i], text, &size) || size != expected ||
            (size && text[0] != '1') || text[size])
            ExitProcess(91);
    }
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
