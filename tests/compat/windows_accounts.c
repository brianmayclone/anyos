// SPDX-License-Identifier: MIT
// May one account reach the windows and the processes of another?
//   accounts window NAME      opens a window for a minute, counts foreign messages
//   accounts attack NAME      tries every way as the current account. Exit code 0:
//                             all refused, 1: something worked, 2: all worked
//   accounts install PATH     (administrator) lets a service with the program PATH
//                             attack the window "root" and then open its own one
//                             and one of a child
// The service writes to C:\ProgramData\accounts-service.txt. It may only look at
// processes of users: Open-query and the like work, reading and ending do not.
#include <stddef.h>
#include <stdint.h>
#define API(t) __declspec(dllimport) t __stdcall
typedef uintptr_t H; typedef uint32_t U; typedef wchar_t W;
API(__declspec(noreturn) void) ExitProcess(U); API(U) GetLastError(void); API(void) SetLastError(U);
API(const W *) GetCommandLineW(void); API(H) GetStdHandle(U); API(int) WriteFile(H, const void *, U, U *, void *);
API(H) CreateFileW(const W *, U, U, void *, U, U, H); API(int) ReadFile(H, void *, U, U *, void *); API(int) CloseHandle(H);
API(U) GetCurrentProcessId(void); API(void) Sleep(U); API(H) OpenProcess(U, int, U); API(int) TerminateProcess(H, U);
API(H) GetModuleHandleW(const W *); API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(U) RegisterClassW(const void *); API(H) DefWindowProcW(H, U, H, H); API(int) PeekMessageW(void *, H, U, U, U);
API(H) DispatchMessageW(const void *); API(H) SendMessageTimeoutW(H, U, H, H, U, U, H *); API(int) PostMessageW(H, U, H, H);
API(H) FindWindowW(const W *, const W *); API(int) IsWindow(H); API(int) SetWindowTextW(H, const W *); API(int) DestroyWindow(H);
API(int) SetWindowPos(H, H, int, int, int, int, U); API(int) ShowWindow(H, int); API(int) IsWindowVisible(H); API(int) GetWindowTextW(H, W *, int);
API(U) GetWindowThreadProcessId(H, U *); API(int) PostThreadMessageW(U, U, H, H); API(H) SetWindowsHookExW(int, void *, H, U);
API(H) OpenSCManagerW(const W *, const W *, U); API(H) CreateServiceW(H, const W *, const W *, U, U, U, U, const W *, const W *, U *, const W *, const W *, const W *);
API(int) StartServiceW(H, U, void *); API(int) DeleteService(H); API(int) StartServiceCtrlDispatcherW(const void *);
API(H) RegisterServiceCtrlHandlerW(const W *, void *); API(int) SetServiceStatus(H, void *);
API(int) MessageBoxW(H, const W *, const W *, U); API(int) SetForegroundWindow(H); API(int) UpdateWindow(H);
API(int) InvalidateRect(H, const void *, int); API(int) Shell_NotifyIconW(U, void *); API(int) GetOpenFileNameW(void *);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *); API(U) GetModuleFileNameW(H, W *, U);
API(int) ReadProcessMemory(H, H, void *, H, H *);
static H out; static volatile U hits, last; static U worked, refused, painted, shown;
static void text(const char *s) { U n = 0, d; while (s[n]) ++n; WriteFile(out, s, n, &d, 0); }
static void number(const char *name, long long v) {
    char b[24]; int i = 24, neg = v < 0; b[--i] = 0; unsigned long long x = neg ? -v : v;
    U y = (U)x; do b[--i] = '0' + y % 10; while (y /= 10);
    if (neg) b[--i] = '-'; text(name); text("="); text(b + i); text(" ");
}
static void report(const char *name, long long ok) { U e = GetLastError(); ok ? ++worked : ++refused; text(name); text(" "); number("ok", ok); number("err", ok ? 0 : e); text("\r\n"); SetLastError(0); }
static H __stdcall proc(H h, U m, H w, H l) {
    if (m == 0x0c || m == 0x400 + 77 || m == 0x10 || m == 0x4a || m == 0x100 || m == 0x233) ++hits, last = m;
    painted += m == 0x0f, shown += m == 0x18 && w;
    return m == 0x10 ? 0 : DefWindowProcW(h, m, w, l);
}
typedef struct { U h, m[3]; } Info; // what the window tells: handle, pid, tid, visible
static void path_of(const W *name, W *p) { const W *a = L"C:\\ProgramData\\accounts-"; while (*a) *p++ = *a++; while (*name) *p++ = *name++; *p = 0; }
static void window(const W *name) {
    struct { U style; void *proc; int a, b; H module, icon, cursor, brush; const W *menu, *cls; } k = {.proc = proc, .module = GetModuleHandleW(0), .cls = L"WxeAccounts"};
    RegisterClassW(&k); SetLastError(0);
    H h = CreateWindowExW(0, k.cls, name, 0x10cf0000, 120, 120, 420, 200, 0, 0, k.module, 0);
    report("window", h != 0); hits = 0;
    W file[80]; path_of(name, file); U pid, tid = GetWindowThreadProcessId(h, &pid), d;
    U info[4] = {(U)h, pid, tid, (U)IsWindowVisible(h)};
    H f = CreateFileW(file, 0x40000000, 7, 0, 2, 0, 0); WriteFile(f, info, 16, &d, 0); CloseHandle(f);
    if (*name == 's') {
        // A window of a service works for the service. Nobody sees it or a box.
        report("Own-visible", IsWindowVisible(h)); report("Own-message", SendMessageTimeoutW(h, 0x400 + 78, 0, 0, 2, 1000, (H[1]){0}) != 0);
        SetForegroundWindow(h); ShowWindow(h, 0); report("Own-hidden", !IsWindowVisible(h)); ShowWindow(h, 5); UpdateWindow(h);
        SetLastError(0); report("Box", MessageBoxW(0, L"Nobody can answer\nthis\x1b[31m question", L"Service", 1));
        // NOTIFYICONDATAW and OPENFILENAMEW with their sizes for this width.
        static H tray[976 / sizeof(H)], open[152 / sizeof(H)]; static W picked[260];
        *(U *)tray = sizeof(H) == 8 ? 976 : 956, tray[1] = h; report("Tray", Shell_NotifyIconW(0, tray));
        *(U *)open = sizeof(H) == 8 ? 152 : 88, open[sizeof(H) == 8 ? 6 : 7] = (H)picked, ((U *)open)[sizeof(H) == 8 ? 14 : 8] = 260; report("Open-file", GetOpenFileNameW(open));
        U before = painted; for (int i = 0; i < 3; ++i) InvalidateRect(h, 0, 1), UpdateWindow(h); report("Repaint", painted - before == 3);
        for (int i = 0; i < 50; ++i) { H msg[8]; while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg); Sleep(100); }
        text("Own "); number("painted", painted); number("shown", shown); number("keys", hits); text("\r\n");
    }
    for (int i = 0; i < 600; ++i) { H msg[8]; while (PeekMessageW(msg, 0, 0, 0, 1)) DispatchMessageW(msg); Sleep(100); }
    text("received "); number("count", hits); number("last", last); text("\r\n");
}
static void attack(const W *name) {
    W file[80], t[64]; path_of(name, file); U i[4] = {0}, d; H r;
    H f = CreateFileW(file, 0x80000000, 7, 0, 3, 0, 0); ReadFile(f, i, 16, &d, 0); CloseHandle(f);
    H h = i[0]; text("target "); number("hwnd", i[0]); number("pid", i[1]); number("visible", i[3]); text("\r\n"); if (!h) { text("no target\r\n"); ExitProcess(9); } SetLastError(0);
    report("FindWindow", FindWindowW(L"WxeAccounts", 0) != 0); report("IsWindow", IsWindow(h)); report("GetWindowText", GetWindowTextW(h, t, 64));
    report("SendMessage", SendMessageTimeoutW(h, 0x400 + 77, 0, 0, 2, 1000, &r) != 0); report("PostMessage", PostMessageW(h, 0x400 + 77, 0, 0));
    report("PostKey", PostMessageW(h, 0x100, 65, 0)); report("PostClose", PostMessageW(h, 0x10, 0, 0)); report("SetWindowText", SetWindowTextW(h, L"taken"));
    struct { H tag; U n; const void *p; } copy = {1, 4, "abc"}; report("CopyData", SendMessageTimeoutW(h, 0x4a, 0, (H)&copy, 2, 1000, &r) != 0);
    report("SetWindowPos", SetWindowPos(h, 0, 5, 5, 50, 50, 0)); report("Hide", ShowWindow(h, 0)); report("Destroy", DestroyWindow(h));
    report("PostThread", PostThreadMessageW(i[2], 0x12, 0, 0)); report("Hook", SetWindowsHookExW(3, (void *)proc, GetModuleHandleW(0), i[2]) != 0);
    static const struct { const char *n; U a; } way[] = {{"Open-all", 0x1fffff}, {"Open-max", 0x2000000}, {"Open-terminate", 1}, {"Open-thread", 2}, {"Open-read", 0x10}, {"Open-write", 0x28}, {"Open-dup", 0x40}, {"Open-query", 0x400}, {"Open-limited", 0x1000}, {"Open-wait", 0x100000}};
    for (U k = 0; k < sizeof way / sizeof *way; ++k) { H p = OpenProcess(way[k].a, 0, i[1]); report(way[k].n, p != 0); if (p) CloseHandle(p); }
    // The widest handle gives no more than the single rights.
    H most = OpenProcess(0x2000000, 0, i[1]);
    if (most) { char b[16]; SetLastError(0); report("Max-read", ReadProcessMemory(most, GetModuleHandleW(0), b, 16, 0)); if (*name != 'o') report("Max-terminate", TerminateProcess(most, 7)); CloseHandle(most); }
}
static H state; static void __stdcall handler(U c) { (void)c; }
static void __stdcall service(U n, W **a) {
    (void)n, (void)a; state = RegisterServiceCtrlHandlerW(L"WxeAccounts", handler); U s[7] = {16, 4, 1}; SetServiceStatus(state, s);
    out = CreateFileW(L"C:\\ProgramData\\accounts-service.txt", 0x40000000, 7, 0, 2, 0, 0);
    attack(L"root"); text("service done\r\n");
    // What a service starts has no desktop either.
    static W self[260], line[] = L"x window svc-child"; static H start[17], made[4]; start[0] = sizeof(H) == 8 ? 104 : 68;
    GetModuleFileNameW(0, self, 260); report("Child", CreateProcessW(self, line, 0, 0, 0, 0, 0, 0, start, made));
    window(L"svc"); s[1] = 1; SetServiceStatus(state, s);
}
void mainCRTStartup(void) {
    out = GetStdHandle((U)-11); const W *c = GetCommandLineW(); if (*c == '"') { ++c; while (*c && *c != '"') ++c; } while (*c && *c != ' ') ++c; while (*c == ' ') ++c;
    const W *arg = c; while (*arg && *arg != ' ') ++arg; while (*arg == ' ') ++arg;
    if (*c == 'w') window(arg); else if (*c == 'a') { attack(arg); ExitProcess(!worked ? 0 : refused ? 1 : 2); }
    else if (*c == 'i') { H m = OpenSCManagerW(0, 0, 0xf003f); H s = CreateServiceW(m, L"WxeAccounts", L"WxeAccounts", 0xf01ff, 0x10, 3, 1, arg, 0, 0, 0, 0, 0); report("create", s != 0); report("start", StartServiceW(s, 0, 0)); DeleteService(s); }
    else { const struct { const W *n; void *p; } table[2] = {{L"WxeAccounts", service}}; StartServiceCtrlDispatcherW(table); }
    ExitProcess(0);
}
