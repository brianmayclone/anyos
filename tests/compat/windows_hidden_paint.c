// SPDX-License-Identifier: MIT
// A hidden window gets no WM_PAINT, neither from the message loop nor from
// UpdateWindow or RedrawWindow. What is to be painted waits until it is shown.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
typedef uintptr_t H;
typedef uint16_t W;
#define API __declspec(dllimport)
API __declspec(noreturn) void __stdcall ExitProcess(U);
API H __stdcall GetModuleHandleA(const char *);
API void __stdcall Sleep(U);
API W __stdcall RegisterClassExW(const void *);
API H __stdcall CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API intptr_t __stdcall DefWindowProcW(H, U, H, intptr_t);
API int __stdcall ShowWindow(H, int);
API int __stdcall UpdateWindow(H);
API int __stdcall RedrawWindow(H, const int *, H, U);
API int __stdcall InvalidateRect(H, const int *, int);
API int __stdcall ValidateRect(H, const int *);
API int __stdcall PeekMessageW(void *, H, U, U, U);
API intptr_t __stdcall DispatchMessageW(const void *);
API int __stdcall DestroyWindow(H);

typedef struct {
    U size, style;
    intptr_t(__stdcall *proc)(H, U, H, intptr_t);
    int class_extra, window_extra;
    H instance, icon, cursor, background;
    const W *menu, *name;
    H small;
} Class;
typedef struct { H hwnd; U msg; H w; intptr_t l; U time; int x, y; U extra; } Message;

static H top, child;
static unsigned tops, children, step;
static intptr_t __stdcall proc(H h, U msg, H w, intptr_t l) {
    if (msg == 15) {
        if (h == top) ++tops;
        else ++children;
        ValidateRect(h, NULL);
        return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}
static void want(int ok) {
    ++step;
    if (!ok) ExitProcess(step);
}
static void pump(void) {
    Message m;
    for (int i = 0; i < 40; ++i) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(10);
    }
}

void mainCRTStartup(void) {
    static Class c;
    c.size = sizeof c;
    c.proc = proc;
    c.instance = GetModuleHandleA(NULL);
    c.name = u"WxeHiddenPaint";
    want(RegisterClassExW(&c) != 0);
    top = CreateWindowExW(0, c.name, u"Hidden", 0xcf0000, 40, 40, 300, 200, 0, 0, c.instance, NULL);
    child = CreateWindowExW(0, c.name, u"", 0x50000000, 10, 10, 80, 40, top, 0, c.instance, NULL);
    want(top && child);
    want(InvalidateRect(top, NULL, 1) && InvalidateRect(child, NULL, 1));
    pump();
    want(!tops && !children); // step 4
    want(UpdateWindow(top) && UpdateWindow(child));
    want(RedrawWindow(top, NULL, 0, 0x101) && RedrawWindow(child, NULL, 0, 0x101));
    want(!tops && !children); // step 7
    ShowWindow(top, 5);
    pump();
    want(tops != 0);
    want(children != 0);
    ShowWindow(child, 0); // only the child
    pump();
    children = 0;
    InvalidateRect(child, NULL, 1);
    pump();
    want(!children && UpdateWindow(child) && !children); // step 10
    ShowWindow(child, 5);
    pump();
    want(children != 0);
    ShowWindow(top, 0);
    pump();
    tops = children = 0;
    want(RedrawWindow(top, NULL, 0, 1) && RedrawWindow(child, NULL, 0, 1));
    pump();
    want(!tops && !children); // step 13
    ShowWindow(top, 5);
    pump();
    want(tops && children);
    want(InvalidateRect(top, NULL, 1));
    tops = 0;
    want(UpdateWindow(top) && tops); // shown: painted at once
    DestroyWindow(top);
    ExitProcess(0);
}
