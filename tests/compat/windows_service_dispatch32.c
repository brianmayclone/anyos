// SPDX-License-Identifier: MIT
// Run as administrator in a disposable WXE guest. The second copy connects
// as an own-process service. The first removes only its own new registration.
#include <stdint.h>
#include <stddef.h>

typedef uint32_t U;
typedef uint16_t W;
typedef struct { const char *name; void (__stdcall *main)(U, char **); } Entry;
#define API __declspec(dllimport) __stdcall
API U OpenSCManagerW(const W *, const W *, U);
API U CreateServiceW(U, const W *, const W *, U, U, U, U, const W *,
                     const W *, U *, const W *, const W *, const W *);
API int StartServiceW(U, U, const W **);
API int StartServiceCtrlDispatcherA(const Entry *);
API U RegisterServiceCtrlHandlerA(const char *, void (__stdcall *)(U));
API U RegisterServiceCtrlHandlerExA(const char *, U (__stdcall *)(U, U, void *, void *), void *);
API int SetServiceStatus(U, const U *);
API int ControlService(U, U, U *);
API int QueryServiceStatus(U, U *);
API int CloseServiceHandle(U);
API int RegDeleteKeyExW(U, const W *, U, U);
API U GetModuleFileNameW(U, W *, U);
API U GetCurrentThreadId(void);
API U GetACP(void);
API U GetLastError(void);
API void Sleep(U);
API __declspec(noreturn) void ExitProcess(U);

static const char name[] = "WXE.Dispatch.A";
static U handle, dispatcher;
static U status[7] = {16, 4, 1};
static void __stdcall ignored(U control) { (void)control; }
static U __stdcall control(U code, U event, void *data, void *ctx) {
    if (GetCurrentThreadId() != dispatcher || ctx != status || event || data) return 87;
    if (code != 1) return 1052;
    status[1] = 3;
    status[2] = 0;
    if (!SetServiceStatus(handle, status)) return 13;
    status[1] = 1;
    if (!SetServiceStatus(handle, status)) return 13;
    return 0;
}
static int same(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}
static void __stdcall service(U count, char **args) {
    // Exercise characters of the code page, empty arguments and the service
    // name from SCM, which is not the empty own-process table name.
    const char *euro = GetACP() == 65001 ? "\xe2\x82\xac" : "\x80";
    const char *text = GetACP() == 65001 ? "\xe2\x82\xac X" : "\x80 X";
    if (GetCurrentThreadId() == dispatcher || count != 4 || !args || !args[0] ||
        !args[1] || !args[2] || !args[3] || args[4] || !same(args[0], name) ||
        !same(args[1], text) || *args[2] || !same(args[3], euro)) return;
    handle = RegisterServiceCtrlHandlerExA(args[0], control, status);
    if (!handle || !SetServiceStatus(handle, status)) return;
    // Services of .NET return here too. They run on until they report their end.
}

static U run(U h) {
    const W *args[] = {L"\u20ac X", L"", L"\u20ac"};
    if (!StartServiceW(h, 3, args)) return 20;
    U state[7];
    for (U i = 0; i < 500; ++i) {
        if (!QueryServiceStatus(h, state)) return 21;
        if (state[1] != 2) break;
        Sleep(10);
    }
    if (state[1] != 4 || state[2] != 1) return 22;
    Sleep(300);
    if (!QueryServiceStatus(h, state) || state[1] != 4) return 25;
    if (!ControlService(h, 1, state) || state[1] != 1) return 23;
    return 0;
}
void mainCRTStartup(void) {
    dispatcher = GetCurrentThreadId();
    const Entry table[] = {{"", service}, {NULL, NULL}};
    if (StartServiceCtrlDispatcherA(table)) ExitProcess(0);
    if (GetLastError() != 1063) ExitProcess(10);
    if (StartServiceCtrlDispatcherA(NULL) || GetLastError() != 87) ExitProcess(11);
    if (RegisterServiceCtrlHandlerA(name, ignored) || GetLastError() != 1063) ExitProcess(12);
    static W line[300] = {'"'};
    U n = GetModuleFileNameW(0, line + 1, 298);
    if (!n || n >= 298) ExitProcess(13);
    line[n + 1] = '"';
    U manager = OpenSCManagerW(NULL, NULL, 3);
    if (!manager) ExitProcess(14);
    U h = CreateServiceW(manager, L"WXE.Dispatch.A", NULL, 0x34, 16, 3, 1,
                         line, NULL, NULL, NULL, NULL, NULL);
    if (!h) ExitProcess(15);
    U rc = run(h);
    CloseServiceHandle(h);
    CloseServiceHandle(manager);
    if (RegDeleteKeyExW(0x80000002u, L"SYSTEM\\CurrentControlSet\\Services\\WXE.Dispatch.A", 0x100, 0)
        && !rc) rc = 24;
    ExitProcess(rc);
}
