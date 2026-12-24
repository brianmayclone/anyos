// SPDX-License-Identifier: MIT
// A program gives its window a region while the system still paints the
// caption, takes the frame over afterwards and changes the region again.
// Exits with 0 or a step number.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U style; H (*proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; U pad; } Msg;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API void Sleep(U);
API W RegisterClassW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H DefWindowProcW(H, U, H, H);
API int PeekMessageW(Msg *, H, U, U, U);
API H DispatchMessageW(const Msg *);
API int ShowWindow(H, int);
API int DestroyWindow(H);
API int GetWindowRect(H, int *);
API int GetClientRect(H, int *);
API int SetWindowPos(H, H, int, int, int, int, U);
API int SetWindowRgn(H, H, int);
API int GetWindowRgn(H, H);
API H CreateRectRgn(int, int, int, int);
API int EqualRgn(H, H);

API int GetSystemMetrics(int);

static int own, changing, changed, placed[2];
static H proc(H h, U m, H w, H l) {
    if (own && m == 0x83 && w) return 0x300; // WM_NCCALCSIZE: all is client, WVR_REDRAW
    if (m == 0x46) ++changing;
    if (m == 0x47) { // WINDOWPOS after two handles and the position
        ++changed;
        placed[0] = ((const int *)l)[6];
        placed[1] = ((const int *)l)[7];
    }
    return DefWindowProcW(h, m, w, l);
}
static void pump(int turns) {
    Msg m;
    while (turns--) {
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        Sleep(10);
    }
}
static int is(H h, int l, int t, int r, int b) {
    H now = CreateRectRgn(0, 0, 0, 0), want = CreateRectRgn(l, t, r, b);
    return GetWindowRgn(h, now) == 2 && EqualRgn(now, want);
}

void mainCRTStartup(void) {
    static const W name[] = {'c', 'r', 0};
    Class c = {.proc = proc, .inst = GetModuleHandleA(0), .name = name};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, 0x00cf0000, 100, 90, 500, 400, 0, 0, c.inst, 0);
    if (!h) ExitProcess(2);
    int client[4], outer[4];
    if (!GetClientRect(h, client) || client[3] >= 400) ExitProcess(3); // system caption
    if (!SetWindowRgn(h, CreateRectRgn(0, 0, 500, 400), 0)) ExitProcess(4);
    if (!is(h, 0, 0, 500, 400)) ExitProcess(5); // window, not client coordinates
    if (!SetWindowRgn(h, 0, 0)) ExitProcess(6);
    H none = CreateRectRgn(0, 0, 0, 0);
    if (GetWindowRgn(h, none)) ExitProcess(7);
    if (!SetWindowRgn(h, CreateRectRgn(0, 0, 500, 400), 1)) ExitProcess(8);

    own = 1;
    if (!SetWindowPos(h, 0, 0, 0, 0, 0, 0x237)) ExitProcess(9); // SWP_FRAMECHANGED
    if (!GetClientRect(h, client) || client[2] != 500 || client[3] != 400) ExitProcess(10);
    if (!GetWindowRect(h, outer) || outer[2] - outer[0] != 500 || outer[3] - outer[1] != 400) ExitProcess(11);
    if (!is(h, 0, 0, 500, 400)) ExitProcess(12);
    ShowWindow(h, 5);
    pump(100);
    if (!SetWindowRgn(h, CreateRectRgn(20, 30, 300, 200), 1)) ExitProcess(13); // cuts everything
    if (!is(h, 20, 30, 300, 200)) ExitProcess(14);
    pump(20);
    if (!SetWindowRgn(h, 0, 1) || GetWindowRgn(h, none)) ExitProcess(15);
    // The program hears of a new size before SetWindowPos returns.
    changing = changed = 0;
    if (!SetWindowPos(h, 0, 0, 0, 450, 350, 0x16) || changing != 1 || changed != 1) ExitProcess(16);
    if (placed[0] != 450 || placed[1] != 350) ExitProcess(17);
    pump(20);
    if (changed != 1) ExitProcess(18); // the echo of the desktop is no news
    // One side beyond the desktop is limited, the other one still counts.
    int most = GetSystemMetrics(59);
    if (most <= GetSystemMetrics(0)) ExitProcess(19);
    if (!SetWindowPos(h, 0, 0, 0, most + 500, 420, 0x16)) ExitProcess(20);
    if (!GetWindowRect(h, outer) || outer[2] - outer[0] != most || outer[3] - outer[1] != 420) ExitProcess(21);
    if (placed[0] != most || placed[1] != 420) ExitProcess(22);
    if (!DestroyWindow(h)) ExitProcess(23);
    ExitProcess(0);
}
