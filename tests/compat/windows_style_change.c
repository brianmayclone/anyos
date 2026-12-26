// SPDX-License-Identifier: MIT
// A window without a frame gets one through SetWindowLongPtr, is maximized
// and loses the frame again. Its outer bounds stay the same throughout.
// Exits with 0 or a step number. Built for both widths.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
#ifdef _M_IX86
#define CALL __stdcall
#define SetWindowLongPtrW SetWindowLongW
#define GetWindowLongPtrW GetWindowLongW
#else
#define CALL
#endif
typedef struct { U style; H (CALL *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; U pad; } Msg;
#define API __declspec(dllimport)
API H CALL GetModuleHandleA(const char *);
API CALL __declspec(noreturn) void ExitProcess(U);
API void CALL Sleep(U);
API U CALL GetLastError(void);
API void CALL SetLastError(U);
API W CALL RegisterClassW(const Class *);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H CALL DefWindowProcW(H, U, H, H);
API int CALL PeekMessageW(Msg *, H, U, U, U);
API H CALL DispatchMessageW(const Msg *);
API int CALL ShowWindow(H, int);
API int CALL IsZoomed(H);
API int CALL GetSystemMetrics(int);
API int CALL IsWindowVisible(H);
API int CALL SetWindowPos(H, H, int, int, int, int, U);
API H CALL SetWindowLongPtrW(H, int, H);
API H CALL GetWindowLongPtrW(H, int);
API int CALL DestroyWindow(H);
API int CALL GetWindowRect(H, int *);
API int CALL GetClientRect(H, int *);
API int CALL AdjustWindowRectEx(int *, U, int, U);

static int size_state = -1, changing, changed, refuse, keep_borders;
static U seen_old, seen_new;
static H CALL proc(H h, U m, H w, H l) {
    if (m == 0x7c) {
        ++changing;
        if (refuse) ((U *)l)[1] = ((U *)l)[0]; // the program keeps its style
    }
    if (m == 0x7d) ++changed, seen_old = ((U *)l)[0], seen_new = ((U *)l)[1];
    if (m == 0x83 && w && keep_borders) { // WM_NCCALCSIZE
        int top = ((int *)l)[1];
        DefWindowProcW(h, m, w, l);
        ((int *)l)[1] = top;
        return 0;
    }
    if (m == 5) size_state = (int)w;
    return DefWindowProcW(h, m, w, l);
}
static void pump(void) {
    Msg m;
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
}
static int wait_state(int state) {
    for (int i = 0; i < 300 && size_state != state; ++i) pump(), Sleep(10);
    return size_state == state;
}
static int size(H h, int client, int w, int height) {
    int r[4];
    return (client ? GetClientRect(h, r) : GetWindowRect(h, r)) && r[2] - r[0] == w && r[3] - r[1] == height;
}

void mainCRTStartup(void) {
    static const W name[] = {'s', 't', 'y', 0};
    const U bare = 0x02080000, framed = 0x02cf0000, popup = 0x82000000;
    Class c = {.proc = proc, .inst = GetModuleHandleA(0), .name = name};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, bare, 100, 90, 640, 480, 0, 0, c.inst, 0);
    if (!h) ExitProcess(2);

    SetLastError(5);
    H old = SetWindowLongPtrW(h, -16, framed);
    if ((old & bare) != bare || GetLastError() || changing != 1 || changed != 1) ExitProcess(3);
    if (seen_old != (U)old || seen_new != framed) ExitProcess(4);
    if ((GetWindowLongPtrW(h, -16) & framed) != framed) ExitProcess(5);
    if (IsWindowVisible(h)) ExitProcess(6);
    if (!SetWindowPos(h, 0, 0, 0, 0, 0, 0x37)) ExitProcess(7); // SWP_FRAMECHANGED
    int frame[4] = {0, 0, 0, 0};
    if (!AdjustWindowRectEx(frame, framed, 0, 0)) ExitProcess(8);
    int w = 640 - (frame[2] - frame[0]), height = 480 - (frame[3] - frame[1]);
    if (!size(h, 0, 640, 480)) ExitProcess(9);
    if (!size(h, 1, w, height)) ExitProcess(10);

    ShowWindow(h, 5);
    if (!wait_state(0) || !IsWindowVisible(h)) ExitProcess(11);
#ifndef _M_IX86 // PE32 does not track the maximized state yet
    ShowWindow(h, 3);
    if (!wait_state(2) || !IsZoomed(h)) ExitProcess(12); // maximized by the desktop
    int big[4];
    if (!GetWindowRect(h, big) || big[2] - big[0] <= 640) ExitProcess(13);
    ShowWindow(h, 9);
    if (!wait_state(0) || IsZoomed(h)) ExitProcess(14);
    for (int i = 0; i < 100 && !size(h, 0, 640, 480); ++i) pump(), Sleep(10);
    if (!size(h, 0, 640, 480)) ExitProcess(15);

    // A program may maximize its window before it gives it a frame.
    H late = CreateWindowExW(0, name, name, bare, 120, 100, 320, 240, 0, 0, c.inst, 0);
    size_state = -1;
    ShowWindow(late, 3);
    if (!IsZoomed(late)) ExitProcess(30);
    SetWindowLongPtrW(late, -16, (GetWindowLongPtrW(late, -16) & 0x11000000) | framed);
    if (!SetWindowPos(late, 0, 0, 0, 0, 0, 0x37) || !wait_state(2) || !IsZoomed(late)) ExitProcess(31);
    int late_size[4];
    for (int i = 0; i < 100 && !(GetWindowRect(late, late_size) && late_size[2] - late_size[0] == big[2] - big[0]); ++i) pump(), Sleep(10);
    if (late_size[2] - late_size[0] != big[2] - big[0]) ExitProcess(32);
    keep_borders = 1; // only the caption goes
    if (!SetWindowPos(late, 0, 0, 0, 0, 0, 0x37)) ExitProcess(33);
    int all[4];
    if (!GetWindowRect(late, late_size) || !GetClientRect(late, all) || all[3] != late_size[3] - late_size[1]) ExitProcess(34);
    keep_borders = 0;
    if (!DestroyWindow(late)) ExitProcess(35);

#endif

    // A menu starts empty and gets its size with the first content.
    H menu = CreateWindowExW(0x08080088, name, name, 0x86000000, 0, 0, 1, 1, h, 0, c.inst, 0);
    if (!menu || !SetWindowPos(menu, 0, 60, 70, 420, 600, 0x54)) ExitProcess(36);
    if (!size(menu, 0, 420, 600)) ExitProcess(37);
    if (!size(menu, 1, 420, 600)) ExitProcess(38);
    if (!DestroyWindow(menu)) ExitProcess(39);

    refuse = 1;
    SetWindowLongPtrW(h, -16, popup);
    if ((GetWindowLongPtrW(h, -16) & framed) != framed) ExitProcess(16);
    refuse = 0;
    SetWindowLongPtrW(h, -16, popup);
    if ((U)GetWindowLongPtrW(h, -16) != (popup | 0x10000000)) ExitProcess(17); // still visible
    if (!SetWindowPos(h, 0, 0, 0, 0, 0, 0x37)) ExitProcess(18);
    if (!size(h, 0, 640, 480) || !size(h, 1, 640, 480)) ExitProcess(19); // no frame

    // A window that fills the screen stays there when only its order or its
    // frame changes, and comes back with a size of its own.
    int sw = GetSystemMetrics(0), sh = GetSystemMetrics(1);
    if (!SetWindowPos(h, 0, 0, 0, sw, sh, 0x20)) ExitProcess(40);
    for (int i = 0; i < 100; ++i) pump(), Sleep(10);
    if (!size(h, 1, sw, sh)) ExitProcess(41);
    size_state = -1;
    if (!SetWindowPos(h, 0, 0, 0, 0, 0, 0x33) || !SetWindowPos(h, 0, 0, 0, sw, sh, 2)) ExitProcess(42);
    for (int i = 0; i < 100; ++i) pump(), Sleep(10);
    if (!size(h, 1, sw, sh) || size_state != -1) ExitProcess(43); // no news of another size
    if (!SetWindowPos(h, 0, 100, 90, 640, 480, 0x20)) ExitProcess(44);
    for (int i = 0; i < 100 && !size(h, 0, 640, 480); ++i) pump(), Sleep(10);
    if (!size(h, 0, 640, 480)) ExitProcess(45);

    SetWindowLongPtrW(h, -20, 0x00040000); // WS_EX_APPWINDOW
    if (!(GetWindowLongPtrW(h, -20) & 0x00040000)) ExitProcess(20);
    SetLastError(0);
    if (SetWindowLongPtrW(h, -16, 0x40000000) || !GetLastError()) ExitProcess(21); // needs SetParent
    pump();
    ExitProcess(0);
}
