// SPDX-License-Identifier: MIT
// A window hears that its frame becomes active (WM_NCACTIVATE) before it hears
// that itself does (WM_ACTIVATE). Exits with 0 or a step number.
typedef __UINTPTR_TYPE__ H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
typedef struct { U style; __INTPTR_TYPE__(__stdcall *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; H pad; } Msg;
API __declspec(noreturn) void __stdcall ExitProcess(U);
API void __stdcall Sleep(U);
API W __stdcall RegisterClassW(const Class *);
API H __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API __INTPTR_TYPE__ __stdcall DefWindowProcW(H, U, H, H);
API int __stdcall PeekMessageW(Msg *, H, U, U, U);
API __INTPTR_TYPE__ __stdcall DispatchMessageW(const Msg *);
API int __stdcall ShowWindow(H, int);

static int step, frame_at, window_at;
static __INTPTR_TYPE__ __stdcall proc(H h, U m, H w, H l) {
    if (m == 0x86 && w && !frame_at) frame_at = ++step;
    if (m == 6 && (w & 0xffff) && !window_at) window_at = ++step;
    return DefWindowProcW(h, m, w, l);
}
void start(void) {
    Class c = {.proc = proc, .name = L"activation"};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, c.name, c.name, 0x00cf0000, 100, 90, 300, 200, 0, 0, 0, 0);
    if (!h) ExitProcess(2);
    ShowWindow(h, 5);
    for (int i = 0; i < 200 && !window_at; ++i) {
        Msg m;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(50);
    }
    if (!window_at) ExitProcess(3);
    if (!frame_at) ExitProcess(4);
    if (frame_at > window_at) ExitProcess(5);
    if (DefWindowProcW(h, 0x86, 0, 0) != 1) ExitProcess(6);
    ExitProcess(0);
}
