// SPDX-License-Identifier: MIT
// A program that somebody started from the desktop belongs to the group
// INTERACTIVE: in its token, and where an access list names the group. A service
// with the same account does not. "windows_interactive service" as
// administrator checks both, without a word only the desktop.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(int) OpenProcessToken(H, U, H *);
API(int) GetTokenInformation(H, U, void *, U, U *);
API(int) CheckTokenMembership(H, const void *, int *);
API(int) EqualSid(const void *, const void *);
API(int) InitializeAcl(void *, U, U);
API(int) AddAccessAllowedAce(void *, U, U, const void *);
API(int) InitializeSecurityDescriptor(void *, U);
API(int) SetSecurityDescriptorDacl(void *, int, void *, int);
API(H) CreateMutexW(const void *, int, const W *);
API(int) DuplicateToken(H, U, H *);
API(int) CreateRestrictedToken(H, U, U, const void *, U, const void *, U, const void *, H *);
API(H) OpenSCManagerW(const W *, const W *, U);
API(H) CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
API(int) StartServiceW(H, U, const W **);
API(int) QueryServiceStatus(H, U *);
API(int) DeleteService(H);
API(int) StartServiceCtrlDispatcherW(const void *);
API(H) RegisterServiceCtrlHandlerW(const W *, void *);
API(int) SetServiceStatus(H, U *);
API(int) WTSQueryUserToken(U, H *);
API(U) WTSGetActiveConsoleSessionId(void);
API(U) GetModuleFileNameW(H, W *, U);
API(const W *) GetCommandLineW(void);
API(void) Sleep(U);
API(int) CloseHandle(H);
API(U) GetLastError(void);
API(__attribute__((noreturn)) void) ExitProcess(U);
#define CHECK(x) do { if (!(x)) { failed(__LINE__); } } while (0)
typedef struct { void *sid; U attributes; } Group;
static const W name[] = L"WxeInteractiveGroup";
static H state; // of the service

static __attribute__((noreturn)) void failed(U line) {
    U status[7] = {16, 1, 0, line};
    if (state) SetServiceStatus(state, status);
    ExitProcess(line);
}
static const U interactive[] = {0x101, 5u << 24, 4}, system[] = {0x101, 5u << 24, 18};

// The error of opening a mutex again whose list names SYSTEM and one group
static U again(const W *name, const void *group) {
    static U acl[64], descriptor[16];
    struct { U size; void *descriptor; int inherit; } security = {sizeof security, descriptor, 0};
    CHECK(InitializeAcl(acl, sizeof acl, 2) && AddAccessAllowedAce(acl, 2, 0x1f0001, system));
    CHECK(!group || AddAccessAllowedAce(acl, 2, 0x1f0001, group));
    CHECK(InitializeSecurityDescriptor(descriptor, 1) && SetSecurityDescriptorDacl(descriptor, 1, acl, 0));
    H first = CreateMutexW(&security, 0, name), second;
    CHECK(first && GetLastError() == 0);
    second = CreateMutexW(&security, 0, name);
    U error = GetLastError();
    CHECK(!second == (error == 5));
    if (second) CloseHandle(second);
    CloseHandle(first);
    return error;
}

// The attributes of INTERACTIVE in this token, 0 without the group. Two parts
// of the token tell the number of groups.
static U attributes(H token) {
    static H data[256];
    U size = 0, found = 0, statistics[14];
    CHECK(GetTokenInformation(token, 2, data, sizeof data, &size));
    const U count = *(U *)data;
    const Group *groups = (Group *)(data + 1);
    for (U i = 0; i < count; ++i)
        if (EqualSid(groups[i].sid, interactive)) found += groups[i].attributes;
    CHECK(GetTokenInformation(token, 10, statistics, sizeof statistics, &size) && statistics[10] == count);
    return found;
}
static int member(H token) {
    int yes = 2;
    CHECK(CheckTokenMembership(token, interactive, &yes) && yes < 2);
    return yes;
}

// A token tells the same whoever asks. Without the group it only counts for
// what a list denies.
static void desktop_token(H token) {
    const Group drop = {(void *)interactive, 0};
    H acting, less, less_acting;
    CHECK(attributes(token) == 7);
    CHECK(DuplicateToken(token, 2, &acting) && attributes(acting) == 7 && member(acting) == 1);
    CHECK(CreateRestrictedToken(token, 0, 1, &drop, 0, 0, 0, 0, &less) && attributes(less) == 0x10);
    CHECK(DuplicateToken(less, 2, &less_acting) && attributes(less_acting) == 0x10 && member(less_acting) == 0);
    CloseHandle(acting), CloseHandle(less), CloseHandle(less_acting);
}

static void __stdcall handler(U code) { (void)code; }
static void __stdcall service(U n, W **a) {
    (void)n, (void)a;
    U status[7] = {16, 4, 1};
    H token, acting, desktop;
    state = RegisterServiceCtrlHandlerW(name, handler);
    SetServiceStatus(state, status);
    CHECK(OpenProcessToken((H)-1, 0xf01ff, &token) && attributes(token) == 0 && member(0) == 0);
    CHECK(DuplicateToken(token, 2, &acting) && attributes(acting) == 0 && member(acting) == 0);
    CHECK(again(L"wxe-interactive-service", interactive) == 5);
    CHECK(WTSQueryUserToken(WTSGetActiveConsoleSessionId(), &desktop));
    desktop_token(desktop);
    status[1] = 1;
    SetServiceStatus(state, status);
}

static void with_service(void) {
    static W path[300];
    U n = 1, status[7] = {0};
    path[0] = '"';
    n += GetModuleFileNameW(0, path + 1, 260);
    for (const W *t = L"\" x"; *t; ++t) path[n++] = *t;
    H manager = OpenSCManagerW(0, 0, 0xf003f);
    CHECK(manager);
    H made = CreateServiceW(manager, name, name, 0xf01ff, 16, 3, 1, path, 0, 0, 0, 0, 0);
    CHECK(made);
    const int started = StartServiceW(made, 0, 0);
    for (U i = 0; started && i < 200 && status[1] != 1; ++i) {
        Sleep(100);
        if (!QueryServiceStatus(made, status)) break;
    }
    DeleteService(made);
    CHECK(started && status[1] == 1);
    if (status[3]) ExitProcess(1000 + status[3]);
}

void start(void) {
    const struct { const W *name; void *start; } table[] = {{name, service}, {0, 0}};
    const W *line = GetCommandLineW();
    U end = 0;
    while (line[end]) ++end;
    if (end > 2 && line[end - 1] == 'x' && line[end - 2] == ' ') ExitProcess(!StartServiceCtrlDispatcherW(table));
    H token;
    CHECK(OpenProcessToken((H)-1, 0xf01ff, &token));
    desktop_token(token);
    CHECK(member(0) == 1);
    CHECK(again(L"wxe-interactive-group", interactive) == 183);
    CHECK(again(L"wxe-interactive-none", 0) == 5);
    if (end > 8 && line[end - 1] == 'e' && line[end - 8] == ' ') with_service();
    ExitProcess(0);
}
