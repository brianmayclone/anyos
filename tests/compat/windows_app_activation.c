// SPDX-License-Identifier: MIT
// WM_ACTIVATEAPP: all top-level windows of a thread hear that it comes to the
// foreground, also hidden ones, and before WM_ACTIVATE. A change between its own
// windows is no news. Another program in front is. Exits with 0 or a step number.
typedef __UINTPTR_TYPE__ H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { U style; __INTPTR_TYPE__(__stdcall *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; H pad; } Msg;
typedef struct { U size; H a, b, c; U n[8]; W show, d; H e[4]; } Startup;
typedef struct { H process, thread; U pid, tid; } Process;
API __declspec(noreturn) void __stdcall ExitProcess(U);
API void __stdcall Sleep(U);
API const W *__stdcall GetCommandLineW(void);
API U __stdcall GetModuleFileNameW(H, W *, U);
API int __stdcall CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, Startup *, Process *);
API int __stdcall TerminateProcess(H, U);
API W __stdcall RegisterClassW(const Class *);
API H __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API __INTPTR_TYPE__ __stdcall DefWindowProcW(H, U, H, H);
API int __stdcall PeekMessageW(Msg *, H, U, U, U);
API __INTPTR_TYPE__ __stdcall DispatchMessageW(const Msg *);
API int __stdcall ShowWindow(H, int);
API H __stdcall CreateEventW(void *, int, int, const W *);
API U __stdcall MsgWaitForMultipleObjectsEx(U, const H *, U, U, U);
API H __stdcall GetCurrentThread(void);
API int __stdcall GetThreadTimes(H, unsigned long long *, unsigned long long *, unsigned long long *, unsigned long long *);

enum { FIRST, SECOND, HIDDEN, CHILD, COUNT };
static H window[COUNT];
static int came[COUNT], went[COUNT], active[COUNT], early, inactive;
static __INTPTR_TYPE__ __stdcall proc(H h, U m, H w, H l) {
    for (int i = 0; i < COUNT; ++i) {
        if (window[i] != h) continue;
        if (m == 0x1c) ++*(w ? &came[i] : &went[i]);
        if (m == 6 && !(w & 0xffff)) inactive = 1;
        if (m == 6 && (w & 0xffff)) {
            if (!came[i] && !active[i]) early = 1;
            ++active[i];
        }
    }
    return DefWindowProcW(h, m, w, l);
}
static unsigned long long spent(void) {
    unsigned long long t[4] = {0};
    return GetThreadTimes(GetCurrentThread(), &t[0], &t[1], &t[2], &t[3]) ? (t[2] + t[3]) / 10000 : 0;
}
static int pump(const int *until, int rounds) {
    for (int i = 0; i < rounds && !(until && *until); ++i) {
        Msg m;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(50);
    }
    return until && *until;
}
void start(void) {
    const W *line = GetCommandLineW();
    int other = 0;
    for (; *line; ++line) other = *line == '!';
    Class c = {.proc = proc, .name = L"app-activation"};
    if (!RegisterClassW(&c)) ExitProcess(1);
    for (int i = 0; i < COUNT; ++i)
        window[i] = CreateWindowExW(0, c.name, c.name, i == CHILD ? 0x40000000 : 0x00cf0000, 100 + 60 * i, 90 + 60 * i,
                                    300, 200, i == CHILD ? window[FIRST] : 0, 0, 0, 0);
    if (!window[FIRST] || !window[SECOND] || !window[HIDDEN] || !window[CHILD]) ExitProcess(2);
    ShowWindow(window[FIRST], 5);
    if (other) {
        pump(0, 1200);
        ExitProcess(0);
    }
    if (!pump(&active[FIRST], 200)) ExitProcess(3);
    pump(0, 6);
    if (early) ExitProcess(4);
    if (came[FIRST] != 1 || came[SECOND] != 1 || came[HIDDEN] != 1 || came[CHILD]) ExitProcess(5);
    ShowWindow(window[SECOND], 5);
    if (!pump(&active[SECOND], 200)) ExitProcess(6);
    pump(0, 10);
    if (came[SECOND] != 1 || went[FIRST] || went[SECOND] || went[HIDDEN]) ExitProcess(7);

    W path[300], args[] = L"other !";
    Startup s = {.size = sizeof s};
    Process p;
    if (!GetModuleFileNameW(0, path, 300) || !CreateProcessW(path, args, 0, 0, 0, 0, 0, 0, &s, &p)) ExitProcess(8);
    // A wait for objects alone looks at no messages. It has to sleep even though
    // the news that the thread has left is due.
    inactive = 0;
    if (!pump(&inactive, 400)) ExitProcess(11);
    int told = went[SECOND];
    H never = CreateEventW(0, 1, 0, 0);
    unsigned long long before = spent();
    if (MsgWaitForMultipleObjectsEx(1, &never, 1000, 0, 0) != 258) ExitProcess(12);
    unsigned long long used = spent() - before;
    int gone = pump(&went[SECOND], 400);
    pump(0, 4);
    int all = went[FIRST] == 1 && went[SECOND] == 1 && went[HIDDEN] == 1 && !went[CHILD];
    TerminateProcess(p.process, 0);
    ExitProcess(told ? 13 : used > 300 ? 14 : !gone ? 9 : !all ? 10 : 0);
}
