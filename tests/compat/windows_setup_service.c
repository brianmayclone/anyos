// SPDX-License-Identifier: MIT
// A service of the machine runs as the account of approved installations. It
// can install programs, but it does not reach the rest of anyOS. Use a clean test
// guest. The user of the desktop creates /tmp/wxe-setup-user with mode 600 and
// may start the program with `look`. Then root starts it without an argument.
// With `stays` the service remains and starts with the computer. It and a task of
// the machine with `task` leave a file below C:\Windows\Temp, whose owner shows
// the account.
// Exit code 0 is success, 1 to 8 is a failure of this program or of the look at
// the endpoints, 100 and more name the step of the service.
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport) __stdcall
H API OpenSCManagerW(const W *, const W *, U);
H API CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
H API OpenServiceW(H, const W *, U);
int API QueryServiceStatus(H, U *);
int API StartServiceW(H, U, const W **);
int API DeleteService(H);
int API StartServiceCtrlDispatcherW(const void *);
H API RegisterServiceCtrlHandlerExW(const W *, U(__stdcall *)(U, U, void *, void *), void *);
int API SetServiceStatus(H, const U *);
long API RegCreateKeyExW(H, const W *, U, W *, U, U, void *, H *, U *);
long API RegSetValueExW(H, const W *, U, U, const void *, U);
long API RegCloseKey(H);
int API AllocateAndInitializeSid(const void *, uint8_t, U, U, U, U, U, U, U, U, void **);
int API CheckTokenMembership(H, void *, int *);
long API RegDeleteKeyW(H, const W *);
H API CreateFileW(const W *, U, U, void *, U, U, H);
int API WriteFile(H, const void *, U, U *, void *);
int API CloseHandle(H);
int API CopyFileW(const W *, const W *, int);
int API DeleteFileW(const W *);
int API CreateDirectoryW(const W *, void *);
int API RemoveDirectoryW(const W *);
U API GetModuleFileNameW(H, W *, U);
U API GetLastError(void);
void API Sleep(U);
__declspec(noreturn) void API ExitProcess(U);
__declspec(dllimport) const W *__stdcall GetCommandLineW(void);
int API SetEnvironmentVariableW(const W *, const W *);
U API GetEnvironmentVariableW(const W *, W *, U);
U API GetCurrentDirectoryW(U, W *);
int API TerminateProcess(H, U);
int API GetExitCodeProcess(H, U *);
int API OpenProcessToken(H, U, H *);
int API CreateRestrictedToken(H, U, U, const void *, U, const void *, U, const void *, H *);
int API CreateProcessAsUserW(H, const W *, W *, void *, void *, int, U, void *, const W *, void *, H *);
int API ImpersonateLoggedOnUser(H);
int API RevertToSelf(void);
int API ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
int API WTSQueryUserToken(U, H *);
U API WTSGetActiveConsoleSessionId(void);
U API RpcServerUseProtseqEpW(const W *, U, const W *, const void *);
U API RpcServerListen(U, U, int);
U API RpcBindingFromStringBindingW(const W *, H *);
U API RpcBindingFree(H *);
U API RpcMgmtIsServerListening(H);

static const W name[] = L"WXE.Setup.Account";
static const W folder[] = L"C:\\Program Files\\Common Files\\WXE Setup Test";
static const W image[] = L"C:\\Program Files\\Common Files\\WXE Setup Test\\service.exe";
static const W file[] = L"C:\\Program Files\\Common Files\\WXE Setup Test\\data.txt";
static const W library[] = L"C:\\Windows\\System32\\wxe-setup-test.dll";
enum { MACHINE = 0x80000002u, WRITES = 0x40000000, READS = 0x80000000u, NONE = -1, DONE = 200 };

static int opens(const W *path, U access, U how) {
    H f = CreateFileW(path, access, 7, 0, how, 0, 0);
    if (f == (H)NONE) return 0;
    U done, ok = access != WRITES || WriteFile(f, "x", 1, &done, 0);
    CloseHandle(f);
    return ok;
}
static int refused(const W *path, U access, U how) {
    return !opens(path, access, how) && GetLastError() == 5;
}
// The error of the first call that fails, with 1, 2 or 3 thousands for creating, writing and deleting
static U stores(U options) {
    H key, machine = (H)(intptr_t)(int)MACHINE;
    static const W path[] = L"SOFTWARE\\WXE Setup Test";
    U one = 1, error = (U)RegCreateKeyExW(machine, path, 0, 0, options, 0xf003f, 0, &key, 0);
    if (error) return 1000 + error;
    error = (U)RegSetValueExW(key, L"One", 0, 4, &one, 4);
    RegCloseKey(key);
    if (error) return 2000 + error;
    error = (U)RegDeleteKeyW(machine, path);
    return error ? 3000 + error : 0;
}
// An endpoint that everyone may use
static int serves(const W *endpoint) {
    void *open;
    return ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GRGWGX;;;WD)", 1, &open, 0) &&
        !RpcServerUseProtseqEpW(L"ncalrpc", 4, endpoint, open);
}
static int found(const W *where) {
    H binding;
    if (RpcBindingFromStringBindingW(where, &binding)) return 0;
    U error = RpcMgmtIsServerListening(binding);
    RpcBindingFree(&binding);
    return !error;
}
#define MACHINE_PORT L"WXE.Setup.Machine"
#define SANDBOX_PORT L"WXE.Setup.Sandbox"
static int machine_found(void) { return found(L"ncalrpc:[WXE.Setup.Machine]"); }
static int sandbox_found(void) { return found(L"ncalrpc:[WXE.Setup.Sandbox]"); }
static int finds_only_the_service(void) { return machine_found() && !sandbox_found(); }

static U ends(H service, int looks) {
    U status[7], result = 0;
    for (U i = 0; i < 1200; ++i) {
        if (!QueryServiceStatus(service, status)) return 90;
        // A stopped service can be gone before its last status was read.
        if (status[3]) result = status[3];
        if (looks && result == DONE) {
            if (!finds_only_the_service()) result = 7;
            looks = 0;
        }
        if (status[1] == 1) return result;
        Sleep(10);
    }
    return 91;
}
static void *administrators(void) {
    static const uint8_t nt[6] = {0, 0, 0, 0, 0, 5};
    void *group;
    return AllocateAndInitializeSid(nt, 2, 32, 544, 0, 0, 0, 0, 0, 0, &group) ? group : 0;
}
static int is_administrator(void) {
    int member = 0;
    return CheckTokenMembership(0, administrators(), &member) && member;
}
static H starts(H token, W *line) {
    U startup[26] = {sizeof(H) == 8 ? 104 : 68};
    H process[4];
    if (!CreateProcessAsUserW(token, image, line, 0, 0, 0, 0, 0, 0, startup, process)) return 0;
    return process[0];
}
static H sandbox;
#ifdef _WIN64
// A program with the number of the account, but without its rights
// 0 is success, 1 to 3 a failure to start it, 10 and more its exit code.
static U starts_sandbox(void) {
    static W line[] = L"service.exe sandbox";
    struct { void *sid; U attributes; } disabled = {administrators(), 0};
    H own, limited;
    if (!OpenProcessToken((H)NONE, 0xf01ff, &own) || !CreateRestrictedToken(own, 0, 1, &disabled, 0, 0, 0, 0, &limited)) return 1;
    if (!(sandbox = starts(limited, line))) return 2;
    U code = 259;
    for (U i = 0; i < 500 && code == 259; ++i) {
        if (sandbox_found()) return 0;
        Sleep(10);
        GetExitCodeProcess(sandbox, &code);
    }
    return code == 259 ? 3 : code;
}
#endif
static const W private[] = L"/tmp/wxe-setup-user";
// The token names the user of the desktop. It gives no right. 0 is success, 1 to 3 is
// what went wrong.
static U acts_for_somebody(void) {
    static W line[] = L"service.exe look";
    H user;
    if (!WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &user)) return 1;
    ImpersonateLoggedOnUser(user);
    int open = opens(private, READS, 3);
    RevertToSelf();
    return open ? 2 : starts(user, line) ? 3 : 0;
}
static int same(const W *a, const W *b) {
    while (*a && (*a | 32) == (*b | 32)) ++a, ++b;
    return *a == *b;
}
static int clean_start(void) {
    W text[260];
    return !GetEnvironmentVariableW(L"SETUP_TEST_PRIVATE", text, 260) && GetCurrentDirectoryW(260, text) &&
        same(text, L"C:\\Windows\\System32");
}
static int starts_another(void) {
    H manager = OpenSCManagerW(0, 0, 1), service = OpenServiceW(manager, L"MSIServer", 0x14);
    return service && StartServiceW(service, 0, 0) && !ends(service, 0);
}

// The first step that goes wrong, DONE if there is none.
static U work(void) {
    U step = 100;
#define CHECK(x) do { ++step; if (!(x)) return step; } while (0)
    CHECK(opens(file, WRITES, 2));                                   // 101 a program
    CHECK(DeleteFileW(file));
    CHECK(opens(library, WRITES, 2));                                // 103 a shared library
    CHECK(DeleteFileW(library));
    U error = stores(0);                                             // settings of the machine
    if (error) return error;
    if ((error = stores(1))) return 10000 + error;                   // those until the next start
    step = 106;
    CHECK(refused(L"/System/etc/wxe-setup-test", WRITES, 2));        // 107 system settings
    CHECK(refused(L"/System/bin/wxe", WRITES, 3));                   // 108 a program of anyOS
    CHECK(refused(L"/System/users/passwd", WRITES, 3));              // 109 the accounts
    CHECK(refused(L"/System/users/directory/wxe.secret", READS, 3));      // 110
    CHECK(refused(L"/System/var/wxe/db/wxe-setup-test", WRITES, 2)); // 111 settings of WXE
    CHECK(starts_another());                                         // 112
    CHECK(is_administrator());                                       // 113
    CHECK(refused(private, READS, 3));                               // 114 a file of the user
    ++step;                                                          // 115, as 501 to 503
    if ((error = acts_for_somebody())) return 500 + error;
    CHECK(clean_start());                                            // 116 nothing from the starter
#ifdef _WIN64
    // Programs of 32 bits cannot make such a token in WXE yet.
    ++step;                                                          // 117, as 601 to 613
    if ((error = starts_sandbox())) return 600 + error;
#else
    ++step;
#endif
    CHECK(serves(MACHINE_PORT) && !RpcServerListen(1, 4, 1) && machine_found()); // 118
    return DONE;
}

static U __stdcall control(U code, U event, void *data, void *context) {
    (void)event, (void)data, (void)context;
    return code == 4 ? 0 : 1052;
}
static void __stdcall service_main(U count, W **args) {
    (void)count;
    H self = RegisterServiceCtrlHandlerExW(args[0], control, 0);
    U status[7] = {16, 4};
    SetServiceStatus(self, status);
    status[3] = work();
    opens(status[3] == DONE ? L"C:\\Windows\\Temp\\wxe-setup-good" : L"C:\\Windows\\Temp\\wxe-setup-bad", WRITES, 2);
    SetServiceStatus(self, status);
    Sleep(3000);
    if (sandbox) TerminateProcess(sandbox, 0);
    status[1] = 1;
    SetServiceStatus(self, status);
}

static int called(const W *how) {
    const W *line = GetCommandLineW(), *last = line;
    for (; *line; ++line)
        if (*line == ' ' && line[1] && line[1] != ' ') last = line + 1;
    return same(last, how);
}

void mainCRTStartup(void) {
    if (called(L"sandbox")) {
        // Neither a shared library nor a setting of the machine
        if (!refused(library, WRITES, 2)) ExitProcess(10);
        if (!stores(0)) ExitProcess(11);
        if (!serves(SANDBOX_PORT)) ExitProcess(12);
        if (RpcServerListen(1, 4, 1)) ExitProcess(13);
        Sleep(60000);
        ExitProcess(0);
    }
    if (called(L"task")) ExitProcess(!opens(L"C:\\Windows\\Temp\\wxe-setup-task", WRITES, 2));
    int stays = called(L"stays");
    if (called(L"look")) {
        for (U i = 0; i < 12000 && !machine_found(); ++i) Sleep(10);
        ExitProcess(!machine_found() ? 8 : sandbox_found() ? 7 : 0);
    }
    const struct { const W *name; void(__stdcall *run)(U, W **); } table[] = {{name, service_main}, {0, 0}};
    if (StartServiceCtrlDispatcherW(table)) ExitProcess(0);
    // Root can do what the service must not, so a refusal there means something. The file stays.
    if (!opens(L"/System/etc/wxe-setup-root", WRITES, 2) || !opens(private, READS, 3) ||
        !opens(L"/System/users/directory/wxe.secret", READS, 3) || !opens(L"/System/bin/wxe", READS, 3)) ExitProcess(6);
    W self[260];
    GetModuleFileNameW(0, self, 260);
    CreateDirectoryW(folder, 0);
    if (!CopyFileW(self, image, 0)) ExitProcess(1);
    H manager = OpenSCManagerW(0, 0, 3);
    if (!manager) ExitProcess(2);
    H service = OpenServiceW(manager, name, 0xf01ff);
    if (!service)
        service = CreateServiceW(manager, name, name, 0xf01ff, 16, stays ? 2 : 3, 1, L"\"C:\\Program Files\\Common Files\\WXE Setup Test\\service.exe\"",
                                 0, 0, 0, 0, 0);
    if (!service) ExitProcess(3);
    SetEnvironmentVariableW(L"SETUP_TEST_PRIVATE", L"x");
    U result = StartServiceW(service, 0, 0) ? ends(service, 1) : 4;
    if (stays) ExitProcess(result == DONE ? 0 : result ? result : 5);
    DeleteService(service);
    DeleteFileW(image);
    RemoveDirectoryW(folder);
    ExitProcess(result == DONE ? 0 : result ? result : 5); // 5: no result arrived
}
