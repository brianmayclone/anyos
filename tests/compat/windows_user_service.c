// SPDX-License-Identifier: MIT
// An ordinary account starts a service of the machine only if the stored list
// of the service says so and its program lies in a protected folder. `install`
// and `remove` ask for an administrator, the test itself has no argument. Exit code 0 is success, 99 the same without the raw
// calls, which the 32-bit library does not offer, else the number of the check.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
H API OpenServiceW(H, const W *, U);
int API QueryServiceStatus(H, U *);
int API ControlService(H, U, U *);
int API StartServiceW(H, U, const W **);
int API DeleteService(H);
int API SetServiceObjectSecurity(H, U, const void *);
int API ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
int API StartServiceCtrlDispatcherW(const void *);
H API RegisterServiceCtrlHandlerExW(const W *, U(__stdcall *)(U, U, void *, void *), void *);
int API SetServiceStatus(H, const U *);
int API GetUserNameW(W *, U *);
int API CopyFileW(const W *, const W *, int);
int API CreateDirectoryW(const W *, void *);
int API DeleteFileW(const W *);
int API RemoveDirectoryW(const W *);
U API GetModuleFileNameW(H, W *, U);
H API GetModuleHandleW(const W *);
H API GetProcAddress(H, const char *);
U API GetLastError(void);
void API Sleep(U);
__declspec(dllimport) const W *__stdcall GetCommandLineW(void);
__declspec(noreturn) void API ExitProcess(U);
U API WaitForSingleObject(H, U);
int API GetExitCodeProcess(H, U *);
typedef struct { U size, mask; H window; const W *verb, *file, *args, *folder; int show; H app; void *list; const W *kind; H key; U hot; H icon, process; } EXECUTE;
int API ShellExecuteExW(EXECUTE *);

#define SAFE L"C:\\Program Files\\Common Files\\WXE User Test"
#define OPEN L"C:\\Program Files\\WXE User Test"
enum { START = 0x10, STOP = 0x20, READ = 0x80000000u, RAW_START = 2, RAW_CONTROL = 4, RAW_REQUEST = 11 };
static const W good[] = L"WXE.User.Good", reads[] = L"WXE.User.Reads", bare[] = L"WXE.User.Bare", outside[] = L"WXE.User.Outside";
static H handle;
static U state[7] = {16, 4, 1};

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static int ends(const W *line, const W *word) {
    const W *a = line, *b = word;
    while (*a) ++a;
    while (*b) ++b;
    while (b > word && a > line)
        if (*--a != *--b) return 0;
    return b == word;
}
static void check(int ok, U number) {
    if (!ok) ExitProcess(number);
}
static U __stdcall control(U code, U kind, void *data, void *context) {
    (void)kind, (void)data, (void)context;
    if (code == 1) state[1] = 1, state[2] = 0;
    SetServiceStatus(handle, state);
    return 0;
}
// Tells in its status whether it runs as the account of installations.
static void __stdcall service(U count, W **args) {
    W user[64];
    U size = 64;
    handle = RegisterServiceCtrlHandlerExW(args[0], control, 0);
    state[4] = GetUserNameW(user, &size) && same(user, L"windows-setup") ? 900 : 1;
    state[5] = count;
    SetServiceStatus(handle, state);
    // In WXE the service ends with this function.
    while (*(volatile U *)(state + 1) != 1) Sleep(50);
}
static U starts(const W *name, U access, U count, const W **args) {
    H manager = OpenSCManagerW(0, 0, 1), s = OpenServiceW(manager, name, access);
    if (!s) return 10000 + GetLastError();
    return StartServiceW(s, count, args) ? 0 : GetLastError();
}
static void make(H manager, const W *name, const W *image, const W *list) {
    H s = CreateServiceW(manager, name, name, 0xf01ff, 16, 3, 0, image, 0, 0, 0, 0, 0);
    check(s != 0, 40);
    void *sd;
    if (list) {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(list, 1, &sd, 0), 41);
        check(SetServiceObjectSecurity(s, 4, sd), 42);
    }
}
static void setup(int on) {
    H manager = OpenSCManagerW(0, 0, 0xf003f);
    check(manager != 0, 30);
    const W *names[] = {good, reads, bare, outside};
    for (U i = 0; i < 4; ++i) {
        U now[7];
        H s = OpenServiceW(manager, names[i], 0xf01ff);
        if (!s) continue;
        ControlService(s, 1, now);
        DeleteService(s);
    }
    Sleep(500);
    DeleteFileW(SAFE L"\\s.exe"), DeleteFileW(OPEN L"\\s.exe");
    RemoveDirectoryW(SAFE), RemoveDirectoryW(OPEN);
    if (!on) return;
    static W own[512];
    GetModuleFileNameW(0, own, 512);
    CreateDirectoryW(SAFE, 0), CreateDirectoryW(OPEN, 0);
    check(CopyFileW(own, SAFE L"\\s.exe", 0) && CopyFileW(own, OPEN L"\\s.exe", 0), 31);
    // Start, stop and read for users, as the setup of a game store does it
    static const W users[] = L"D:(A;;CCLCSWRPWPDTLOCRRC;;;BU)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)";
    make(manager, good, L"\"" SAFE L"\\s.exe\" serve", users);
    make(manager, reads, L"\"" SAFE L"\\s.exe\" serve", L"D:(A;;CCLCSWLOCRRC;;;BU)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)");
    make(manager, bare, L"\"" SAFE L"\\s.exe\" serve", 0);
    make(manager, outside, L"\"" OPEN L"\\s.exe\" serve", users);
}
void mainCRTStartup(void) {
    const W *line = GetCommandLineW();
    if (ends(line, L" serve")) {
        static const W any[] = L"";
        const struct { const W *name; H run; } table[2] = {{any, (H)service}, {0, 0}};
        ExitProcess(StartServiceCtrlDispatcherW(table) ? 0 : 1);
    }
    if (ends(line, L" setup") || ends(line, L" clean")) {
        setup(ends(line, L" setup"));
        ExitProcess(0);
    }
    if (ends(line, L" install") || ends(line, L" remove")) {
        static W own[512];
        static EXECUTE e;
        U code = 0;
        GetModuleFileNameW(0, own, 512);
        e.size = sizeof e, e.mask = 0x40, e.verb = L"runas", e.file = own, e.show = 1;
        e.args = ends(line, L" install") ? L"setup" : L"clean";
        check(ShellExecuteExW(&e) && e.process, 20);
        WaitForSingleObject(e.process, 60000);
        check(GetExitCodeProcess(e.process, &code), 21);
        ExitProcess(code);
    }
    check(starts(reads, START, 0, 0) == 10005, 1);
    check(starts(bare, START, 0, 0) == 10005, 2);
    check(starts(outside, START, 0, 0) == 5, 3);
    check(starts(good, 0xf01ff, 0, 0) == 10005, 4);
    // Past the library: no program of the caller, and nothing without a list
    typedef U(__stdcall * Raw)(U, H, H, H);
    Raw raw = (Raw)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "WxeService");
    static struct { uint64_t image, tail; U count; W data[24]; } packet;
    const W *own = L"C:\\Program Files\\WXE User Test\\s.exe";
    if (raw) {
        packet.image = (H)own, packet.tail = (H)L"serve", packet.count = 1;
        const W *names[] = {good, reads, bare, outside};
        for (U i = 0; i < 4; ++i) {
            U n = 0;
            do packet.data[n] = 0; while (++n < 24);
            for (n = 0; names[i][n] && n < 23; ++n) packet.data[n] = names[i][n];
            check(raw(RAW_START, (H)names[i], (H)&packet, 4 + 2 * (n + 1)) == 5, 5);
            if (i) check(raw(RAW_REQUEST, (H)names[i], (H)&packet, 4 + 2 * (n + 1)) == 5, 6);
        }
    }
    const W *args[] = {L"one", L"two"};
    check(starts(good, READ | START | STOP, 2, args) == 0, 7);
    U now[7];
    H manager = OpenSCManagerW(0, 0, 1), s = OpenServiceW(manager, good, READ | START | STOP);
    check(s && QueryServiceStatus(s, now), 8);
    for (U i = 0; i < 100 && now[1] == 2; ++i) Sleep(50), QueryServiceStatus(s, now);
    check(now[1] == 4 && now[4] == 900 && now[5] == 3, 9);
    check(!StartServiceW(s, 0, 0) && GetLastError() == 1056, 10);
    check(!ControlService(s, 1, now) && GetLastError() == 5, 11);
    if (raw) check(raw(RAW_CONTROL, (H)good, 1, (H)now) == 5, 12);
    check(!DeleteService(s), 13);
    ExitProcess(raw ? 0 : 99); // 99: all but the raw calls
}
