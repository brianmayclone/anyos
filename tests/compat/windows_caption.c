// SPDX-License-Identifier: MIT
// A window that paints its own caption: maximized state, placement, system
// commands and the messages that report them. Exits with 0 or a step number.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U style; H (*proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } Class;
typedef struct { H h; U m; H w, l; U time; int x, y; U pad; } Msg;
typedef struct { U length, flags, show; int min[2], max[2], r[4]; } Placement;
typedef struct { H h, after; int x, y, cx, cy; U flags; } Pos;
#define API __declspec(dllimport)
API H GetModuleHandleA(const char *);
API __declspec(noreturn) void ExitProcess(U);
API void Sleep(U);
API W RegisterClassW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H DefWindowProcW(H, U, H, H);
API H SendMessageW(H, U, H, H);
API int PeekMessageW(Msg *, H, U, U, U);
API H DispatchMessageW(const Msg *);
API int ShowWindow(H, int);
API int IsZoomed(H);
API int IsWindow(H);
API int GetWindowRect(H, int *);
API int GetClientRect(H, int *);
API int GetWindowPlacement(H, Placement *);
API int SetWindowPlacement(H, const Placement *);
API int GetSystemMetrics(int);

static int size_state = -1, state_changes, active = -1, closing;
static H proc(H h, U m, H w, H l) {
    if (m == 0x83 && w) { // WM_NCCALCSIZE
        int *r = (int *)l, left = r[0], top = r[1], right = r[2], bottom = r[3];
        int border = GetSystemMetrics(33) + GetSystemMetrics(92);
        H result = DefWindowProcW(h, m, w, l);
        if (IsZoomed(h)) r[0] = left + border, r[1] = top + border, r[2] = right - border, r[3] = bottom - border;
        else r[0] = left, r[2] = right, r[3] = bottom, (void)top;
        return result;
    }
    if (m == 5) size_state = (int)w;
    if (m == 0x47 && ((Pos *)l)->flags & 0x8000) ++state_changes;
    if (m == 0x86) active = (int)w;
    if (m == 0x10) closing = 1;
    return DefWindowProcW(h, m, w, l);
}
static int wait_state(int state) {
    for (int i = 0; i < 300; ++i) {
        Msg m;
        while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
        if (size_state == state) return 1;
        Sleep(10);
    }
    return 0;
}
static int same(const int *a, const int *b) { return a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]; }

void mainCRTStartup(void) {
    static const W name[] = {'c', 'a', 'p', 0};
    Class c = {.proc = proc, .inst = GetModuleHandleA(0), .name = name};
    if (!RegisterClassW(&c)) ExitProcess(1);
    H h = CreateWindowExW(0, name, name, 0x00cf0000, 100, 90, 500, 400, 0, 0, c.inst, 0);
    if (!h) ExitProcess(2);
    ShowWindow(h, 5);
    if (!wait_state(0) || IsZoomed(h)) ExitProcess(3);
    for (int i = 0; i < 20; ++i) { size_state = -1; if (active == 1) break; Msg m; while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m); Sleep(50); }
    if (active != 1) ExitProcess(4); // WM_NCACTIVATE
    int normal[4], big[4], client[4];
    if (!GetWindowRect(h, normal) || normal[2] - normal[0] != 500 || normal[3] - normal[1] != 400) ExitProcess(5);

    ShowWindow(h, 3);
    if (!IsZoomed(h)) ExitProcess(6); // at once, before any message
    Placement p = {.length = sizeof p};
    if (!GetWindowPlacement(h, &p) || p.show != 3 || !same(p.r, normal)) ExitProcess(7);
    if (!wait_state(2) || !IsZoomed(h) || !state_changes) ExitProcess(8);
    if (!GetWindowRect(h, big) || big[2] - big[0] <= 500 || !GetClientRect(h, client)) ExitProcess(9);
    if (client[2] != big[2] - big[0] || client[3] != big[3] - big[1]) ExitProcess(10); // no second caption

    if (!SetWindowPlacement(h, &p) || !IsZoomed(h)) ExitProcess(11); // keeps its size
    int now[4];
    if (!GetWindowRect(h, now) || !same(now, big)) ExitProcess(12);

    int before = state_changes;
    SendMessageW(h, 0x112, 0xf120, 0); // SC_RESTORE
    if (IsZoomed(h)) ExitProcess(13);
    if (!wait_state(0) || IsZoomed(h) || state_changes == before) ExitProcess(14);
    for (int i = 0; i < 100 && !(GetWindowRect(h, now) && same(now, normal)); ++i) { wait_state(9 - 9); Sleep(10); }
    if (!same(now, normal)) ExitProcess(15);
    if (!GetWindowPlacement(h, &p) || p.show != 1 || !same(p.r, normal)) ExitProcess(16);

    size_state = -1;
    SendMessageW(h, 0x112, 0xf030, 0); // SC_MAXIMIZE
    if (!wait_state(2) || !IsZoomed(h)) ExitProcess(17);
    SendMessageW(h, 0x112, 0xf060, 0); // SC_CLOSE
    ExitProcess(closing && !IsWindow(h) ? 0 : 18);
}
