// SPDX-License-Identifier: MIT
// Services that need others, changes to a service, and hives replaced by
// RegOverridePredefKey. Place it at C:\needs.exe, run it as administrator.
// Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef void *H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(void) Sleep(u32);
API(u16 *) GetCommandLineW(void);
API(H) CreateEventW(void *, int, int, const u16 *);
API(int) SetEvent(H);
API(u32) WaitForSingleObject(H, u32);
API(H) OpenSCManagerW(const u16 *, const u16 *, u32);
API(H) CreateServiceW(H, const u16 *, const u16 *, u32, u32, u32, u32, const u16 *, const u16 *, u32 *, const u16 *,
                      const u16 *, const u16 *);
API(int) ChangeServiceConfigW(H, u32, u32, u32, const u16 *, const u16 *, u32 *, const u16 *, const u16 *, const u16 *,
                              const u16 *);
API(int) QueryServiceConfigW(H, void *, u32, u32 *);
API(int) StartServiceW(H, u32, const u16 **);
API(int) ControlService(H, u32, u32 *);
API(int) QueryServiceStatus(H, u32 *);
API(int) DeleteService(H);
API(H) RegisterServiceCtrlHandlerW(const u16 *, void *);
API(int) SetServiceStatus(H, const u32 *);
API(int) StartServiceCtrlDispatcherW(const void *);
API(long) RegOverridePredefKey(H, H);
API(long) RegCreateKeyExW(H, const u16 *, u32, u16 *, u32, u32, void *, H *, u32 *);
API(long) RegOpenKeyExW(H, const u16 *, u32, u32, H *);
API(long) RegDeleteKeyW(H, const u16 *);
API(long) RegCloseKey(H);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define HIVE(n) ((H)(__INTPTR_TYPE__)(int)(0x80000000u + (n)))
static H stop, reporter;
static void report(u32 state) {
    u32 status[] = {16, state, state == 4 ? 1 : 0, 0, 0, 0, 0};
    SetServiceStatus(reporter, status);
}
static void __stdcall control(u32 code) {
    if (code == 1) SetEvent(stop);
}
static void __stdcall service(u32 count, u16 **names) {
    (void)count;
    stop = CreateEventW(0, 1, 0, 0);
    reporter = RegisterServiceCtrlHandlerW(names[0], control);
    report(2);
    Sleep(100); // The dependent service must not start before the report.
    report(4);
    WaitForSingleObject(stop, 60000);
    report(1);
}
static u32 state(H h) {
    u32 status[7];
    CHECK(QueryServiceStatus(h, status));
    return status[1];
}
static void end(H h) {
    u32 status[7];
    for (u32 i = 0; i < 500 && state(h) == 2; ++i) Sleep(10); // Takes no control before it runs.
    if (state(h) != 1) CHECK(ControlService(h, 1, status));
    for (u32 i = 0; i < 500 && state(h) != 1; ++i) Sleep(10);
    CHECK(state(h) == 1);
    for (u32 i = 0; i < 100 && !DeleteService(h); ++i) Sleep(20);
}
void __stdcall start(void) {
    u16 *line = GetCommandLineW();
    while (*line) ++line;
    if (line[-1] == '!') {
        const void *table[] = {L"", (const void *)service, 0, 0};
        ExitProcess(!StartServiceCtrlDispatcherW(table));
    }
    H scm = OpenSCManagerW(0, 0, 0xf003f);
    CHECK(scm);
    static const u16 image[] = L"C:\\needs.exe !";
    H base = CreateServiceW(scm, L"WxeNeedsBase", 0, 0xf01ff, 16, 3, 1, image, 0, 0, 0, 0, 0);
    CHECK(base);
    H top = CreateServiceW(scm, L"WxeNeedsTop", 0, 0xf01ff, 16, 2, 1, image, 0, 0, L"RPCSS\0WxeNeedsBase\0", 0, 0);
    CHECK(top);
    union { struct { u32 type, start, error; u16 *binary, *group; u32 tag; u16 *needs; } c; char room[2048]; } config;
    u32 n;
    CHECK(QueryServiceConfigW(top, &config, sizeof config, &n) && config.c.start == 2);
    CHECK(config.c.needs[0] == 'R' && config.c.needs[6] == 'W' && !config.c.needs[19]);
    CHECK(StartServiceW(top, 0, 0) && state(base) == 4);
    end(top);
    end(base);

    // One that is missing, then without it
    top = CreateServiceW(scm, L"WxeNeedsTop", 0, 0xf01ff, 16, 3, 1, image, 0, 0, L"WxeNeedsBase\0", 0, 0);
    CHECK(top && !StartServiceW(top, 0, 0) && GetLastError() == 1075);
    CHECK(ChangeServiceConfigW(top, ~0u, 2, ~0u, 0, 0, 0, L"\0", 0, 0, L"Needs nothing"));
    CHECK(QueryServiceConfigW(top, &config, sizeof config, &n) && config.c.start == 2 && config.c.error == 1);
    CHECK(!config.c.needs || !*config.c.needs);
    CHECK(StartServiceW(top, 0, 0));
    end(top);

    // Deleted while it runs: it goes on, and its entry goes when it has stopped.
    // Several times, the new entry must not meet the removal of the old one.
    for (u32 round = 0; round < 8; ++round) {
        base = CreateServiceW(scm, L"WxeNeedsBase", 0, 0xf01ff, 16, 3, 1, image, 0, 0, 0, 0, 0);
        CHECK(base && StartServiceW(base, 0, 0));
        for (n = 0; n < 500 && state(base) != 4; ++n) Sleep(10);
        CHECK(DeleteService(base) && state(base) == 4);
        CHECK(!DeleteService(base) && GetLastError() == 1072);
        CHECK(!CreateServiceW(scm, L"WxeNeedsBase", 0, 0xf01ff, 16, 3, 1, image, 0, 0, 0, 0, 0) && GetLastError() == 1072);
        u32 last[7];
        CHECK(ControlService(base, 1, last));
        H again = 0;
        for (n = 0; n < 500; ++n) {
            again = CreateServiceW(scm, L"WxeNeedsBase", 0, 0xf01ff, 16, 3, 1, image, 0, 0, 0, 0, 0);
            if (again) break;
            CHECK(GetLastError() == 1072);
            Sleep(10);
        }
        CHECK(again && state(again) == 1 && DeleteService(again));
    }

    // Registrations below HKCR land in the other key while it stands in.
    H other, key;
    CHECK(!RegCreateKeyExW(HIVE(1), L"Software\\WxeOverride", 0, 0, 0, 0xf003f, 0, &other, 0));
    CHECK(!RegOverridePredefKey(HIVE(0), other) && !RegCloseKey(other));
    CHECK(!RegCreateKeyExW(HIVE(0), L"Wxe.Entry", 0, 0, 0, 0xf003f, 0, &key, 0) && !RegCloseKey(key));
    CHECK(!RegOverridePredefKey(HIVE(0), 0));
    CHECK(RegOpenKeyExW(HIVE(0), L"Wxe.Entry", 0, 1, &key) == 2);
    CHECK(!RegDeleteKeyW(HIVE(1), L"Software\\WxeOverride\\Wxe.Entry"));
    CHECK(!RegDeleteKeyW(HIVE(1), L"Software\\WxeOverride"));
    CHECK(RegOverridePredefKey((H)8, 0) == 6);
    ExitProcess(0);
}
