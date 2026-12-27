// SPDX-License-Identifier: MIT
// Services and what they start are in session 0, everything on the desktop is in
// its session, also an installation that somebody approved.
//   sessionnumber          any program on the desktop: 0 if its own session and
//                          those of a child and a grandchild are the one of the
//                          desktop
//   sessionnumber setup    the same, then with a service, its child and grandchild,
//                          which cannot ask the user anything either. Run it
//                          as administrator or as an approved installation.
// Exit code 0 is success, everything else the number of the failed check.
#include <stddef.h>
#include <stdint.h>
#define API(t) __declspec(dllimport) t __stdcall
typedef uintptr_t H;
typedef uint32_t U;
typedef wchar_t W;
API(__declspec(noreturn) void) ExitProcess(U);
API(const W *) GetCommandLineW(void);
API(U) GetCurrentProcessId(void);
API(int) ProcessIdToSessionId(U, U *);
API(U) WTSGetActiveConsoleSessionId(void);
API(U) GetModuleFileNameW(H, W *, U);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
API(U) WaitForSingleObject(H, U);
API(int) GetExitCodeProcess(H, U *);
API(int) CloseHandle(H);
API(void) Sleep(U);
API(H) CreateFileW(const W *, U, U, void *, U, U, H);
API(int) ReadFile(H, void *, U, U *, void *);
API(int) WriteFile(H, const void *, U, U *, void *);
API(int) DeleteFileW(const W *);
API(H) OpenSCManagerW(const W *, const W *, U);
API(H) CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
API(int) StartServiceW(H, U, void *);
API(int) DeleteService(H);
API(int) StartServiceCtrlDispatcherW(const void *);
API(H) RegisterServiceCtrlHandlerW(const W *, void *);
API(int) SetServiceStatus(H, void *);
API(int) OpenProcessToken(H, U, H *);
API(int) GetTokenInformation(H, U, void *, U, U *);
API(int) MessageBoxW(H, const W *, const W *, U);
API(U) GetLastError(void);
API(void) SetLastError(U);

static const W name[] = L"WxeSessionNumber", result[] = L"C:\\ProgramData\\wxe-session-number.bin";
static W self[262];

static U own(void) {
    U id = ~0u, again = ~0u, size;
    H token;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &id)) return ~0u;
    // The token tells the same.
    if (!OpenProcessToken((H)-1, 8, &token) || !GetTokenInformation(token, 12, &again, 4, &size)) return ~0u;
    CloseHandle(token);
    return id == again ? id : ~0u;
}

// Starts this program again. The child ends with its session, or with an error if
// it does not agree with the one of the grandchild. `seen` is what the parent
// hears about it.
static U child(U *seen, int last) {
    static W lines[2][8] = {L"x child", L"x leaf"};
    W *line = lines[last];
    H start[17] = {sizeof(H) == 8 ? 104 : 68}, made[4] = {0};
    U code = ~0u;
    if (!CreateProcessW(self, line, 0, 0, 0, 0, 0, 0, start, made)) return ~0u;
    U pid = (U)made[2];
    if (!ProcessIdToSessionId(pid, seen)) *seen = ~0u;
    if (WaitForSingleObject(made[0], 20000) || !GetExitCodeProcess(made[0], &code)) code = ~0u;
    CloseHandle(made[0]);
    CloseHandle(made[1]);
    return code;
}

// Without a desktop nobody can answer, and the question says so at once. On a
// desktop it would wait for the user, so there it is not asked.
static U answer_of_child(int last) {
    U session = own(), seen;
    if (!session) {
        SetLastError(0);
        if (MessageBoxW(0, L"Nobody sees this", name, 0) || GetLastError() != 1459) return 0xe1;
    }
    if (!last && (child(&seen, 1) != session || seen != session)) return 0xe2;
    return session;
}

static void __stdcall handler(U c) { (void)c; }
static void __stdcall service(U n, W **a) {
    (void)n, (void)a;
    H state = RegisterServiceCtrlHandlerW(name, handler);
    U s[7] = {16, 4, 1}, answer[4] = {GetCurrentProcessId(), own()}, done;
    SetServiceStatus(state, s);
    answer[2] = child(&answer[3], 0);
    H file = CreateFileW(result, 0x40000000, 0, 0, 2, 0, 0);
    WriteFile(file, answer, 16, &done, 0);
    // The other side asks for the session of this process, too.
    CloseHandle(file);
    Sleep(4000);
    s[1] = 1;
    SetServiceStatus(state, s);
}

static U with_service(void) {
    static W path[270];
    U n = 0, answer[4] = {0}, done = 0, seen = ~0u;
    path[n++] = '"';
    for (U i = 0; self[i]; ++i) path[n++] = self[i];
    for (const W *t = L"\" service"; *t; ++t) path[n++] = *t;
    DeleteFileW(result);
    H manager = OpenSCManagerW(0, 0, 0xf003f);
    if (!manager) return 10;
    H made = CreateServiceW(manager, name, name, 0xf01ff, 0x10, 3, 1, path, 0, 0, 0, 0, 0);
    if (!made) return 11;
    U started = (U)StartServiceW(made, 0, 0);
    for (U i = 0; started && i < 200 && done != 16; ++i) {
        Sleep(100);
        H file = CreateFileW(result, 0x80000000, 0, 0, 3, 0, 0);
        if (file == (H)-1) continue;
        ReadFile(file, answer, 16, &done, 0);
        CloseHandle(file);
    }
    int known = done == 16 && ProcessIdToSessionId(answer[0], &seen);
    // WXE does not remove a service that still runs (1072).
    for (U i = 0; i < 150 && !DeleteService(made) && GetLastError() == 1072; ++i) Sleep(100);
    DeleteFileW(result);
    if (!started) return 12;
    if (done != 16) return 13;
    if (answer[1]) return 14; // the service
    if (answer[2]) return 15; // its child or grandchild
    if (answer[3]) return 16; // what the service hears about the child
    return known && !seen ? 0 : 17;
}

void mainCRTStartup(void) {
    const W *c = GetCommandLineW();
    int quoted = *c == '"';
    if (quoted) for (++c; *c && *c != '"';) ++c;
    while (*c && *c != ' ') ++c;
    while (*c == ' ') ++c;
    GetModuleFileNameW(0, self, 260);
    if (c[0] == 'c' || c[0] == 'l') ExitProcess(answer_of_child(c[0] == 'l'));
    if (c[0] == 's' && c[2] == 'r') {
        const struct { const W *n; void *p; } table[2] = {{name, service}};
        StartServiceCtrlDispatcherW(table);
        ExitProcess(0);
    }
    U desktop = WTSGetActiveConsoleSessionId(), seen;
    if (!desktop || desktop == ~0u) ExitProcess(1);
    if (own() != desktop) ExitProcess(2);
    if (child(&seen, 0) != desktop) ExitProcess(3);
    if (seen != desktop) ExitProcess(4);
    ExitProcess(c[0] == 's' ? with_service() : 0);
}
