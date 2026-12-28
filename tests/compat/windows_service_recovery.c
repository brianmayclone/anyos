// SPDX-License-Identifier: MIT
// A service that fails is started again as its recovery settings say. Place it
// at C:\recover.exe, run it as administrator. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef void *H;
#define API(type) __declspec(dllimport) type __stdcall
API(_Noreturn void) ExitProcess(u32);
API(u32) GetLastError(void);
API(void) Sleep(u32);
API(u32) GetTickCount(void);
API(u16 *) GetCommandLineW(void);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, const void *, H *);
API(H) OpenSCManagerW(const u16 *, const u16 *, u32);
API(H) OpenServiceW(H, const u16 *, u32);
API(H) CreateServiceW(H, const u16 *, const u16 *, u32, u32, u32, u32, const u16 *, const u16 *, u32 *, const u16 *,
                      const u16 *, const u16 *);
API(int) ChangeServiceConfig2W(H, u32, const void *);
API(int) QueryServiceConfig2W(H, u32, void *, u32, u32 *);
API(int) StartServiceW(H, u32, const u16 **);
API(int) QueryServiceStatus(H, u32 *);
API(int) ControlService(H, u32, u32 *);
API(int) DeleteService(H);
API(H) RegisterServiceCtrlHandlerW(const u16 *, void *);
API(int) SetServiceStatus(H, const u32 *);
API(int) StartServiceCtrlDispatcherW(const void *);
API(long) RegCreateKeyExW(H, const u16 *, u32, u16 *, u32, u32, void *, H *, u32 *);
API(long) RegQueryValueExW(H, const u16 *, u32 *, u32 *, void *, u32 *);
API(long) RegSetValueExW(H, const u16 *, u32, u32, const void *, u32);
API(long) RegCloseKey(H);
API(long) RegDeleteKeyW(H, const u16 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define MACHINE ((H)(__INTPTR_TYPE__)(int)0x80000002u)
// The failures of a name count for a minute, so each width has its own.
#ifdef _WIN64
#define NAME(kind) L"WxeRecover64" kind
#else
#define NAME(kind) L"WxeRecover32" kind
#endif
typedef struct { u32 kind, delay; } Action;
typedef struct { u32 reset; const u16 *reboot, *command; u32 count; const Action *actions; } Actions;

// How often the service ran. The service itself counts.
static u32 runs(int add) {
    H key;
    u32 n = 0, size = 4;
    CHECK(!RegCreateKeyExW(MACHINE, L"Software\\WxeRecovery", 0, 0, 0, 0xf003f, 0, &key, 0));
    RegQueryValueExW(key, L"Runs", 0, 0, &n, &size);
    n = add < 0 ? 0 : n + (u32)add;
    CHECK(!RegSetValueExW(key, L"Runs", 0, 4, &n, 4) && !RegCloseKey(key));
    return n;
}
static volatile int asked;
static void __stdcall control(u32 code) { if (code == 1) asked = 1; }
static void __stdcall service(u32 count, u16 **names) {
    H reporter = RegisterServiceCtrlHandlerW(names[0], control);
    u32 status[] = {16, 4, 0, 0, 0, 0, 0};
    (void)count;
    SetServiceStatus(reporter, status);
    runs(1);
    Sleep(200);
    const u16 *n = names[0];
    while (*n) ++n;
    if (n[-1] == 'S' || n[-1] == 's') { // runs until somebody stops it
        status[2] = 1;
        SetServiceStatus(reporter, status);
        while (!asked) Sleep(50);
    }
    if (n[-1] == 'C' || n[-1] == 'c') ExitProcess(5); // without a word
    status[1] = 1, status[3] = n[-1] == 'E' || n[-1] == 'e' ? 31 : 0;
    SetServiceStatus(reporter, status);
}
static int comes(u32 wanted, u32 patience) {
    for (u32 begin = GetTickCount(); GetTickCount() - begin < patience; Sleep(100))
        if (runs(0) >= wanted) return 1;
    return 0;
}
static H make(H scm, const u16 *name) {
    H old = OpenServiceW(scm, name, 0x10000); // of a run that was cut off
    if (old) DeleteService(old);
    H made = CreateServiceW(scm, name, 0, 0xf01ff, 16, 3, 1, L"C:\\recover.exe !", 0, 0, 0, 0, 0);
    CHECK(made);
    runs(-1);
    return made;
}
static void drop(H h) {
    for (u32 i = 0; i < 100; ++i, Sleep(50))
        if (DeleteService(h)) return;
    CHECK(0);
}
void __stdcall start(void) {
    u16 *line = GetCommandLineW();
    while (*line) ++line;
    if (line[-1] == '!') {
        const void *table[] = {L"", (const void *)service, 0, 0};
        ExitProcess(!StartServiceCtrlDispatcherW(table));
    }
    // Without automatic services nobody has started it with the system. A
    // second one ends by itself.
    static u16 watcher[] = L"C:\\Windows\\System32\\services.exe";
    __INTPTR_TYPE__ info[13] = {104};
    H made[3];
    if (sizeof(H) == 4) info[0] = 68;
    CHECK(CreateProcessW(0, watcher, 0, 0, 0, 0, 0, 0, info, made));
    H scm = OpenSCManagerW(0, 0, 0xf003f);
    u32 status[7];
    CHECK(scm);

    // ---- the settings come back ----
    H crash = make(scm, NAME(L"C"));
    union { Actions a; u32 flag; char room[1024]; } got;
    u32 need = 0;
    CHECK(QueryServiceConfig2W(crash, 2, &got, sizeof got, &need) && need == sizeof(Actions) && !got.a.count && !got.a.command);
    CHECK(QueryServiceConfig2W(crash, 4, &got, 4, &need) && need == 4 && !got.flag);
    static const Action twice[] = {{1, 500}, {1, 1500}, {0, 0}};
    const Actions wish = {60, 0, L"tool.exe %1%", 3, twice};
    CHECK(ChangeServiceConfig2W(crash, 2, &wish));
    CHECK(!QueryServiceConfig2W(crash, 2, &got, 8, &need) && GetLastError() == 122 && need > sizeof(Actions) + sizeof twice);
    CHECK(QueryServiceConfig2W(crash, 2, &got, sizeof got, &need) && got.a.reset == 60 && got.a.count == 3 && !got.a.reboot);
    CHECK(got.a.actions[1].kind == 1 && got.a.actions[1].delay == 1500 && got.a.command[0] == 't' && got.a.command[11] == '%');
    const Actions only_text = {0, 0, L"", 0, 0}; // removes the command, keeps the list
    CHECK(ChangeServiceConfig2W(crash, 2, &only_text) && QueryServiceConfig2W(crash, 2, &got, sizeof got, &need));
    CHECK(got.a.count == 3 && got.a.reset == 60 && !got.a.command);
    static const Action wrong[] = {{9, 0}};
    const Actions bad = {0, 0, 0, 1, wrong};
    CHECK(!ChangeServiceConfig2W(crash, 2, &bad) && GetLastError() == 87);
    H weak = OpenServiceW(scm, NAME(L"C"), 2); // may change, may not start
    CHECK(weak && !ChangeServiceConfig2W(weak, 2, &wish) && GetLastError() == 5);

    // ---- two restarts, not a third ----
    CHECK(StartServiceW(crash, 0, 0) && comes(3, 15000));
    Sleep(4000);
    CHECK(runs(0) == 3);
    drop(crash);

    // ---- a reported error counts only with the flag ----
    H error = make(scm, NAME(L"E"));
    static const Action once[] = {{1, 0}, {0, 0}};
    const Actions one = {60, 0, 0, 2, once};
    CHECK(ChangeServiceConfig2W(error, 2, &one) && StartServiceW(error, 0, 0) && comes(1, 5000));
    Sleep(3000);
    CHECK(runs(0) == 1);
    const u32 on = 1;
    CHECK(ChangeServiceConfig2W(error, 4, &on) && QueryServiceConfig2W(error, 4, &got, 4, &need) && got.flag == 1);
    CHECK(StartServiceW(error, 0, 0) && comes(3, 15000));
    drop(error);

    // ---- an orderly end stays an end ----
    H calm = make(scm, NAME(L"O"));
    CHECK(ChangeServiceConfig2W(calm, 2, &one) && ChangeServiceConfig2W(calm, 4, &on) && StartServiceW(calm, 0, 0));
    Sleep(3000);
    CHECK(runs(0) == 1);
    drop(calm);

    // ---- stopped by hand stays stopped, and can be started by hand ----
    H hand = make(scm, NAME(L"S"));
    CHECK(ChangeServiceConfig2W(hand, 2, &one) && ChangeServiceConfig2W(hand, 4, &on));
    for (u32 round = 1; round <= 2; ++round) {
        CHECK(StartServiceW(hand, 0, 0) && comes(round, 10000));
        u32 i = 0;
        while (!ControlService(hand, 1, status) && ++i < 50) Sleep(100);
        CHECK(i < 50);
        Sleep(3000);
        CHECK(runs(0) == round && QueryServiceStatus(hand, status) && status[1] == 1);
    }
    drop(hand);

    // ---- one that always fails at once does not keep the computer busy ----
    H busy = make(scm, NAME(L"B-C"));
    static const Action always[] = {{1, 0}};
    const Actions endless = {60, 0, 0, 1, always};
    CHECK(ChangeServiceConfig2W(busy, 2, &endless) && StartServiceW(busy, 0, 0) && comes(3, 15000));
    const u32 before = runs(0);
    Sleep(5000);
    const u32 more = runs(0) - before;
    drop(busy);
    CHECK(more >= 1 && more <= 11);
    CHECK(!RegDeleteKeyW(MACHINE, L"Software\\WxeRecovery"));
    ExitProcess(0);
}
