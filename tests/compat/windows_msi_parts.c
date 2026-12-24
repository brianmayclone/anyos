// SPDX-License-Identifier: MIT
// Packages with fonts, service settings, program actions and rows without
// data, and a package without any file. The program is its own payload: the
// installed copy is the service and the program of the action.
#include <stdint.h>
typedef uint16_t Unit;
typedef unsigned u32;
#define IMPORT __declspec(dllimport)
IMPORT u32 __stdcall MsiInstallProductW(const Unit *, const Unit *);
IMPORT u32 __stdcall MsiConfigureProductExW(const Unit *, int, int, const Unit *);
IMPORT __declspec(noreturn) void __stdcall ExitProcess(u32);
IMPORT Unit *__stdcall GetCommandLineW(void);
IMPORT u32 __stdcall GetModuleFileNameW(uintptr_t, Unit *, u32);
IMPORT u32 __stdcall GetCurrentDirectoryW(u32, Unit *);
IMPORT u32 __stdcall GetFileAttributesW(const Unit *);
IMPORT int __stdcall DeleteFileW(const Unit *);
IMPORT uintptr_t __stdcall CreateFileW(const Unit *, u32, u32, void *, u32, u32, uintptr_t);
IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
IMPORT int __stdcall CloseHandle(uintptr_t);
IMPORT u32 __stdcall GetLastError(void);
IMPORT void __stdcall Sleep(u32);
IMPORT long __stdcall RegOpenKeyExW(uintptr_t, const Unit *, u32, u32, uintptr_t *);
IMPORT long __stdcall RegQueryValueExW(uintptr_t, const Unit *, u32 *, u32 *, void *, u32 *);
IMPORT long __stdcall RegCloseKey(uintptr_t);
IMPORT uintptr_t __stdcall OpenSCManagerW(const Unit *, const Unit *, u32);
IMPORT uintptr_t __stdcall OpenServiceW(uintptr_t, const Unit *, u32);
IMPORT int __stdcall StartServiceW(uintptr_t, u32, const Unit **);
IMPORT int __stdcall QueryServiceStatus(uintptr_t, u32 *);
IMPORT int __stdcall CloseServiceHandle(uintptr_t);
IMPORT int __stdcall StartServiceCtrlDispatcherW(const void *);
IMPORT uintptr_t __stdcall RegisterServiceCtrlHandlerW(const Unit *, void *);
IMPORT int __stdcall SetServiceStatus(uintptr_t, const u32 *);

#define NAME L"AnyMsiParts"
#define SERVICE L"SYSTEM\\CurrentControlSet\\Services\\" NAME
#define MARK L"C:\\Program Files (x86)\\MsiParts\\action.txt"
#define PARTS L"{5E2B2B0C-6A0E-4C2F-9C37-0A7C5B0F6D11}"
#define EMPTY L"{0B7E31A4-7D1B-49C6-8B4A-6D7B6C2E9F52}"
// Setup programs name their caches freely. The cabinet lies next to the package.
#define PACKAGE L"C:\\AnyMsi.Parts.With.A.Long.Name.For.A.Cache.Directory,version=1.0.0.0\\parts.msi"
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

static uintptr_t handle;
static volatile int stopping;

static void state(u32 now) {
    u32 status[7] = {16, now, now == 4 ? 1u : 0, 0, 0, 0, 0};
    SetServiceStatus(handle, status);
}
static void __stdcall control(u32 code) {
    if (code == 1) stopping = 1;
}
static void __stdcall service(u32 count, Unit **arguments) {
    (void)count, (void)arguments;
    handle = RegisterServiceCtrlHandlerW(NAME, (void *)control);
    state(4);
    while (!stopping) Sleep(20);
    state(1);
}

static int same(const Unit *a, const Unit *b, u32 n) {
    for (u32 i = 0; i < n; ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}
static int contains(const Unit *text, const Unit *part) {
    u32 n = 0;
    while (part[n]) ++n;
    for (; *text; ++text) {
        u32 i = 0;
        while (i < n && text[i] == part[i]) ++i;
        if (i == n) return 1;
    }
    return 0;
}

// Compare a value of the machine hive, or check that it does not exist.
static int value(const Unit *path, const Unit *name, u32 kind, const void *data, u32 size) {
    static Unit found[512];
    uintptr_t key;
    // The packages have 32-bit components. Services and fonts exist only once.
    u32 view = contains(path, L"Software\\AnyMsi") ? 0x200 : 0x100;
    long status = RegOpenKeyExW(0x80000002u, path, 0, 0x20019 | view, &key);
    if (status) return !data && status == 2;
    u32 type = 0, n = sizeof found;
    status = RegQueryValueExW(key, name, 0, &type, found, &n);
    RegCloseKey(key);
    if (!data) return status == 2;
    return !status && type == kind && n == size && same(found, data, size / 2);
}
#define TEXT(path, name, text) value(path, name, 1, text, sizeof text)
#define NONE(path, name) value(path, name, 0, 0, 0)

static void installed(void) {
    static const u32 unrestricted = 1;
    static const Unit list[] = L"SeImpersonatePrivilege\0SeDebugPrivilege\0";
    static const Unit fonts[] = L"Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";
    CHECK(20, GetFileAttributesW(L"C:\\Windows\\Fonts\\anymsi-demo.ttf") != UINT32_MAX);
    CHECK(21, TEXT(fonts, L"Any Msi Demo (TrueType)", L"anymsi-demo.ttf"));
    CHECK(22, value(SERVICE, L"ServiceSidType", 4, &unrestricted, 4));
    CHECK(23, value(SERVICE, L"RequiredPrivileges", 7, list, sizeof list));
    CHECK(24, TEXT(L"Software\\AnyMsiParts", L"Empty", L""));
    // The program action ran in the directory of the package.
    Unit text[128];
    u32 n = 0;
    uintptr_t file = CreateFileW(MARK, 0x80000000u, 1, 0, 3, 0, 0);
    CHECK(25, file != UINTPTR_MAX && ReadFile(file, text, sizeof text, &n, 0));
    CloseHandle(file);
    static const Unit directory[] = L"C:\\Program Files (x86)\\MsiParts";
    CHECK(26, n / 2 >= sizeof directory / 2 - 1 && same(text, directory, sizeof directory / 2 - 1));
}

void mainCRTStartup(void) {
    Unit path[260];
    GetModuleFileNameW(0, path, 260);
    if (contains(path, L"MsiParts")) {
        if (contains(GetCommandLineW(), L" action")) {
            Unit directory[260];
            u32 n = GetCurrentDirectoryW(260, directory), done;
            uintptr_t file = CreateFileW(MARK, 0x40000000u, 0, 0, 2, 0, 0);
            CHECK(9, file != UINTPTR_MAX && WriteFile(file, directory, 2 * n, &done, 0));
            CloseHandle(file);
            // The row continues after a failure.
            ExitProcess(7);
        }
        const void *table[4] = {NAME, (void *)service, 0, 0};
        ExitProcess(StartServiceCtrlDispatcherW(table) ? 0 : GetLastError());
    }
    for (int round = 0; round < 2; ++round) {
        u32 status = MsiInstallProductW(PACKAGE, L"");
        if (status) ExitProcess(status);
        installed();
        uintptr_t scm = OpenSCManagerW(0, 0, 1), svc = OpenServiceW(scm, NAME, 0x14);
        CHECK(30, svc && StartServiceW(svc, 0, 0));
        u32 now[7] = {0};
        for (int i = 0; i < 200 && now[1] != 4; ++i) {
            CHECK(31, QueryServiceStatus(svc, now));
            Sleep(50);
        }
        CHECK(32, now[1] == 4);
        CloseServiceHandle(svc);
        // The removal stops the running service first.
        status = MsiConfigureProductExW(PARTS, 0, 2, L"REMOVE=ALL");
        if (status) ExitProcess(status);
        svc = OpenServiceW(scm, NAME, 4);
        CHECK(33, !svc && GetLastError() == 1060);
        CloseServiceHandle(scm);
        CHECK(34, NONE(L"Software\\AnyMsiParts", L"Empty") && NONE(SERVICE, L"ServiceSidType"));
        CHECK(35, NONE(L"Software\\Microsoft\\Windows NT\\CurrentVersion\\Fonts", L"Any Msi Demo (TrueType)"));
        CHECK(36, GetFileAttributesW(L"C:\\Windows\\Fonts\\anymsi-demo.ttf") == UINT32_MAX);
        DeleteFileW(MARK);

        status = MsiInstallProductW(L"C:\\empty.msi", L"");
        if (status) ExitProcess(status);
        CHECK(40, TEXT(L"Software\\AnyMsiEmpty", L"Version", L"1.0.0"));
        CHECK(41, !MsiConfigureProductExW(EMPTY, 0, 2, L"REMOVE=ALL"));
        CHECK(42, NONE(L"Software\\AnyMsiEmpty", L"Version"));
    }
    // Two products write different content to one value. The later one wins.
    static const Unit shared[] = L"Software\\AnyMsiShared";
    #define OWNER(text) TEXT(shared, L"Owner", L"anyOS MSI " text)
    CHECK(50, NONE(shared, L"Owner"));
    for (int first = 0; first < 2; ++first) {
        CHECK(51, !MsiInstallProductW(L"C:\\empty.msi", L"") && OWNER(L"Empty"));
        // A failed installation brings the former content back.
        CHECK(52, MsiInstallProductW(PACKAGE, L"FAIL=1") == 1603 && OWNER(L"Empty"));
        CHECK(53, NONE(SERVICE, L"ServiceSidType"));
        CHECK(54, !MsiInstallProductW(PACKAGE, L"") && OWNER(L"Parts"));
        CHECK(55, !MsiConfigureProductExW(first ? PARTS : EMPTY, 0, 2, L"REMOVE=ALL"));
        CHECK(56, OWNER(L"Parts"));
        CHECK(57, !MsiConfigureProductExW(first ? EMPTY : PARTS, 0, 2, L"REMOVE=ALL"));
        CHECK(58, NONE(shared, L"Owner"));
        DeleteFileW(MARK);
    }
    ExitProcess(0);
}
