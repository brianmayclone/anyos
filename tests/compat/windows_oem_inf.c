// SPDX-License-Identifier: MIT
// An INF is stored as oemN.inf and removed again. One of its sections writes a
// value. Another brings a driver of the kernel. Its file and its entry are there
// like on Windows, but nothing starts it. Exit code 0, or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
#define API(t) __declspec(dllimport) t __stdcall
API(int) SetupCopyOEMInfW(const W *, const W *, U, U, W *, U, U *, W **);
API(int) SetupUninstallOEMInfW(const W *, U, void *);
API(int) SetupUninstallOEMInfA(const char *, U, void *);
API(uintptr_t) CreateFileW(const W *, U, U, void *, U, U, uintptr_t);
API(int) WriteFile(uintptr_t, const void *, U, U *, void *);
API(int) CloseHandle(uintptr_t);
API(int) DeleteFileW(const W *);
API(U) GetFileAttributesW(const W *);
API(U) GetLastError(void);
API(void) InstallHinfSectionW(uintptr_t, uintptr_t, const W *, int);
API(U) RegGetValueW(uintptr_t, const W *, const W *, U, U *, void *, U *);
API(U) RegDeleteKeyW(uintptr_t, const W *);
API(uintptr_t) OpenSCManagerW(const W *, const W *, U);
API(uintptr_t) OpenServiceW(uintptr_t, const W *, U);
API(int) QueryServiceConfigW(uintptr_t, void *, U, U *);
API(int) QueryServiceStatusEx(uintptr_t, U, U *, U, U *);
API(int) StartServiceW(uintptr_t, U, const W **);
API(int) CloseServiceHandle(uintptr_t);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define DRIVER L"C:\\Users\\Public\\wxehinf.sys"
#define INSTALLED L"C:\\Windows\\System32\\drivers\\wxehinf.sys"
#define SOURCE L"C:\\Users\\Public\\wxe-oem.inf"

#define L16 "0123456789abcdef"
#define L64 L16 L16 L16 L16
#define LONG L64 L64 L64 L64

static int marked(void) {
    return !RegGetValueW((uintptr_t)(intptr_t)(int)0x80000001, L"Software\\WXE.Hinf", L"Mark", 0xffff, 0, 0, 0);
}

void start(void) {
    static const char text[] = "[Version]\r\nSignature=\"$WINDOWS NT$\"\r\nProvider=WXE\r\n"
        "[DefaultInstall]\r\nAddReg=Plain\r\n[Plain]\r\nHKLM,Software\\WXE.Hinf,Plain,,x\r\n"
        "[DestinationDirs]\r\nDefaultDestDir=12\r\n[SourceDisksFiles]\r\nwxehinf.sys=1\r\n[SourceDisksNames]\r\n1=\"Disk\",,,\r\n"
        "[Driver.NT]\r\nCopyFiles=Files\r\n[Files]\r\nwxehinf.sys,,,0x60\r\n"
        "[Driver.NT.Services]\r\nAddService=wxehinf,,Service ; comment\r\n"
        "[Service]\r\nDisplayName=%Name%\r\nServiceType=1\r\nStartType=2\r\nErrorControl=1\r\n"
        "ServiceBinary=%12%\\wxehinf.sys\r\n[Strings]\r\nName=\"WXE driver\"\r\nLong=\"" LONG "x\"\r\n"
        "[Remove.NT]\r\nDelFiles=Files\r\n[Remove.NT.Services]\r\nDelService=wxehinf,0x200\r\n"
        "[Refused.NT]\r\nCopyFiles=Files\r\n[Refused.NT.Services]\r\nAddService=wxehinf,,Other\r\n"
        "[Other]\r\nServiceType=1\r\nStartType=3\r\nErrorControl=1\r\nServiceBinary=%12%\\wxehinf.sys\r\n"
        "AddReg=Relative\r\n[Relative]\r\nHKR,,Value,,x\r\n"
#define REFUSED(name, row, extra) "[" name ".NT]\r\nCopyFiles=Files\r\nAddReg=Mark\r\n[" name ".NT.Services]\r\n" row "\r\n[" name \
        ".S]\r\nServiceType=1\r\nServiceBinary=%12%\\wxehinf.sys\r\n" extra "\r\n"
        REFUSED("Bad1", "AddService=wxehinf,,Bad1.S", "StartType=5\r\nErrorControl=1")
        REFUSED("Bad2", "AddService=wxehinf,,Bad2.S", "StartType=3\r\nErrorControl=4")
        REFUSED("Bad3", "AddService=wxehinf,,Bad3.S", "StartType=3\r\nErrorControl=1\r\nSecurity=\"D:\"")
        REFUSED("Bad4", "AddService=wxehinf,,Bad4.S,Log", "StartType=3\r\nErrorControl=1\r\n[Log]")
        REFUSED("Bad5", "AddService=wxehinf,0x800,Bad5.S", "StartType=3\r\nErrorControl=1")
        REFUSED("Bad6", "AddService=wxehinf,,Bad6.S", "StartType=3\r\nErrorControl=1\r\nDisplayName=%Missing%")
        REFUSED("Bad7", "AddService=wxe/hinf,,Bad7.S", "StartType=3\r\nErrorControl=1")
        REFUSED("Bad8", "AddService=wxehinf,,Bad8.S", "StartType=3\r\nErrorControl=1\r\nDisplayName=%Long%")
        REFUSED("Bad9", "AddService=wxehinf,,Bad9.S", "StartType=3\r\nErrorControl=1\r\nLoadOrderGroup=%Long%")
        "[BadA.NT]\r\nCopyFiles=Files\r\nAddReg=Mark\r\n[BadA.NT.Services]\r\nAddService=wxehinf,,BadA.S\r\n"
        "[BadA.S]\r\nServiceType=16\r\nStartType=1\r\nErrorControl=1\r\nServiceBinary=%12%\\wxehinf.sys\r\n"
        "[BadB.NT]\r\nCopyFiles=Files\r\nAddReg=Mark\r\n[BadB.NT.Services]\r\nAddService=wxehinf,,Fine.S\r\n"
        "AddService=WxeHinf,,Kind.S\r\n"
        "[Kind.NT]\r\nAddReg=Mark\r\n[Kind.NT.Services]\r\nAddService=wxehinf,,Kind.S\r\n"
        "[Kind.S]\r\nServiceType=16\r\nStartType=3\r\nErrorControl=1\r\nServiceBinary=%12%\\wxehinf.sys\r\n"
        REFUSED("Fine", "AddService=wxehinf,2,Fine.S", "StartType=3\r\nErrorControl=1")
        "[Mark]\r\nHKCU,Software\\WXE.Hinf,Mark,,x\r\n";
    uintptr_t file = CreateFileW(SOURCE, 0x40000000, 0, 0, 2, 0x80, 0);
    U done, need = 0;
    CHECK(file != UINTPTR_MAX && WriteFile(file, text, sizeof text - 1, &done, 0) && CloseHandle(file));
    file = CreateFileW(DRIVER, 0x40000000, 0, 0, 2, 0x80, 0);
    CHECK(file != UINTPTR_MAX && WriteFile(file, "none", 4, &done, 0) && CloseHandle(file));
    uintptr_t service;
    if (!(service = OpenSCManagerW(0, 0, 2))) {
        // Without the right to create a service not even the own registry changes.
        CHECK(GetLastError() == 5);
        InstallHinfSectionW(0, 0, L"Fine 128 " SOURCE, 0);
        CHECK(GetLastError() == 5 && GetFileAttributesW(INSTALLED) == ~0u && !marked());
        CHECK(DeleteFileW(DRIVER) && DeleteFileW(SOURCE));
        ExitProcess(0);
    }
    CHECK(CloseServiceHandle(service));
    W path[260], *name = 0;
    CHECK(SetupCopyOEMInfW(SOURCE, 0, 0, 0, path, 260, &need, &name));
    U n = 0;
    while (path[n]) ++n;
    CHECK(need == n + 1 && name > path && name < path + n);
    CHECK(name[-1] == '\\' && name[0] == 'o' && name[1] == 'e' && name[2] == 'm');
    CHECK(GetFileAttributesW(path) != ~0u);
    // The same file keeps its name, a small buffer is refused.
    W again[260];
    CHECK(SetupCopyOEMInfW(SOURCE, 0, 0, 0, again, 260, 0, 0));
    for (U i = 0; i <= n; ++i) CHECK(again[i] == path[i]);
    CHECK(!SetupCopyOEMInfW(SOURCE, 0, 0, 0, again, 4, &need, 0) && GetLastError() == 122 && need == n + 1);
    CHECK(!SetupCopyOEMInfW(0, 0, 0, 0, 0, 0, 0, 0) && GetLastError() == 87);
    // Only such copies can be removed.
    CHECK(!SetupUninstallOEMInfA("machine.inf", 0, 0) && GetLastError() == 0xe000023c);
    CHECK(!SetupUninstallOEMInfA("oem1.inf\\..\\x", 0, 0) && GetLastError() == 0xe000023c);
    CHECK(SetupUninstallOEMInfW(name, 1, 0));
    CHECK(GetFileAttributesW(path) == ~0u);
    CHECK(!SetupUninstallOEMInfW(name, 1, 0) && GetLastError() == 2);
    const uintptr_t machine = (uintptr_t)(intptr_t)(int)0x80000002;
    uintptr_t manager = OpenSCManagerW(0, 0, 1);
    CHECK(manager);
    // What is not supported leaves nothing behind.
    InstallHinfSectionW(0, 0, L"Refused 128 " SOURCE, 0);
    CHECK(GetFileAttributesW(INSTALLED) == ~0u && !OpenServiceW(manager, L"wxehinf", 5) && GetLastError() == 1060);
    static const W *const bad[] = {L"Bad1 128 " SOURCE, L"Bad2 128 " SOURCE, L"Bad3 128 " SOURCE,
                                   L"Bad4 128 " SOURCE, L"Bad5 128 " SOURCE, L"Bad6 128 " SOURCE, L"Bad7 128 " SOURCE,
                                   L"Bad8 128 " SOURCE, L"Bad9 128 " SOURCE, L"BadA 128 " SOURCE, L"BadB 128 " SOURCE};
    for (U i = 0; i < sizeof bad / sizeof *bad; ++i) {
        InstallHinfSectionW(0, 0, bad[i], 0);
        if (!GetLastError() || GetFileAttributesW(INSTALLED) != ~0u || marked()) ExitProcess(1000 + i);
        CHECK(!OpenServiceW(manager, L"wxehinf", 5) && GetLastError() == 1060);
    }
    for (int twice = 0; twice < 2; ++twice) {
        InstallHinfSectionW(0, 0, L"Driver 128 " SOURCE, 0);
        CHECK(GetFileAttributesW(INSTALLED) != ~0u);
        service = OpenServiceW(manager, L"wxehinf", 0x15);
        CHECK(service);
        static union { struct { U type, start, error; W *binary, *group; U tag; W *needs, *account, *display; } c; char room[2048]; } config;
        CHECK(QueryServiceConfigW(service, &config, sizeof config, &need));
        CHECK(config.c.type == 1 && config.c.start == 2 && config.c.error == 1 && config.c.display[0] == 'W');
        // ERROR_DRIVER_BLOCKED, and it is still stopped.
        U state[9] = {0};
        CHECK(!StartServiceW(service, 0, 0) && GetLastError() == 1275);
        CHECK(QueryServiceStatusEx(service, 0, state, sizeof state, &need) && state[0] == 1 && state[1] == 1);
        CHECK(CloseServiceHandle(service));
    }
    // A driver does not turn into a program.
    InstallHinfSectionW(0, 0, L"Kind 128 " SOURCE, 0);
    CHECK(GetLastError() == 87 && !marked());
    InstallHinfSectionW(0, 0, L"Remove 128 " SOURCE, 0);
    CHECK(GetFileAttributesW(INSTALLED) == ~0u && !OpenServiceW(manager, L"wxehinf", 5) && GetLastError() == 1060);
    CHECK(CloseServiceHandle(manager) && DeleteFileW(DRIVER));
    InstallHinfSectionW(0, 0, L"DefaultInstall 128 " SOURCE, 0);
    CHECK(!RegGetValueW(machine, L"Software\\WXE.Hinf", L"Plain", 0xffff, 0, 0, 0));
    CHECK(!RegDeleteKeyW(machine, L"Software\\WXE.Hinf"));
    CHECK(DeleteFileW(SOURCE));
    ExitProcess(0);
}
