// SPDX-License-Identifier: MIT
// Activating a hidden window must not put it on the screen. The program can
// only check what it is told, so the test driver looks at a screenshot while
// it waits: only the window "Seen" may be there. "Hidden Window", empty or
// magenta, appears with the argument "show" only. Exit 0, or the line that failed.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uintptr_t H;
typedef unsigned U;
typedef uint16_t W;
API __declspec(noreturn) void ExitProcess(U);
API const char *GetCommandLineA(void);
API U GetTickCount(void);
API void Sleep(U);
API H CreateSolidBrush(U);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API int ShowWindow(H, int);
API int IsWindowVisible(H);
API int SetForegroundWindow(H);
API int BringWindowToTop(H);
API H SetActiveWindow(H);
API H DefWindowProcW(H, U, H, H);
typedef struct { H h; U msg; H w, l; U time; int x, y; } Msg;
API int PeekMessageW(Msg *, H, U, U, U);
API H DispatchMessageW(const Msg *);
typedef struct { U style; H (__stdcall *proc)(H, U, H, H); int a, b; H instance, icon, cursor, brush; const W *menu, *name; } Class;
API W RegisterClassW(const Class *);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

static void pump(U ms) {
    Msg m;
    for (U start = GetTickCount(); GetTickCount() - start < ms; Sleep(5))
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static H __stdcall proc(H h, U m, H w, H l) { return DefWindowProcW(h, m, w, l); }
static H make(const W *name, U colour, int x) {
    Class c = {.proc = proc, .name = name, .brush = CreateSolidBrush(colour)};
    CHECK(RegisterClassW(&c));
    H h = CreateWindowExW(0, name, name, 0xcf0000, x, 120, 300, 200, 0, 0, 0, 0);
    CHECK(h);
    return h;
}

void __stdcall mainCRTStartup(void) {
    H seen = make(L"Seen", 0x00ff00, 80), hidden = make(L"Hidden Window", 0xff00ff, 420);
    ShowWindow(seen, 5);
    pump(500);
    SetForegroundWindow(hidden);
    pump(200);
    BringWindowToTop(hidden);
    pump(200);
    SetActiveWindow(hidden);
    pump(200);
    CHECK(!IsWindowVisible(hidden) && IsWindowVisible(seen));
    const char *args = GetCommandLineA();
    while (*args) ++args;
    if (args[-1] == 'w') { // "show"
        ShowWindow(hidden, 5);
        CHECK(IsWindowVisible(hidden));
        SetForegroundWindow(hidden);
    }
    pump(6000);
    ExitProcess(0);
}
