// SPDX-License-Identifier: MIT
// Windows without a resize frame can be sized later, and a size beyond the
// screen is cut instead of refused.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned long long H;
#define API __declspec(dllimport) __stdcall
typedef struct { U style; void *proc; int extra[2]; H instance, icon, cursor, brush; const W *menu, *name; } Class;
API W RegisterClassW(const Class *);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API long long DefWindowProcW(H, U, H, long long);
API int SetWindowPos(H, H, int, int, int, int, U);
API int GetWindowRect(H, int *);
API int GetClientRect(H, int *);
API int DestroyWindow(H);
API int GetSystemMetrics(int);
API int AdjustWindowRectEx(int *, U, int, U);
API __declspec(noreturn) void ExitProcess(U);
API int ClientToScreen(H, int *);
static int moves;
static long long last_move;
static long long proc(H h, U m, H w, long long l) {
    if (m == 3) ++moves, last_move = l;
    return DefWindowProcW(h, m, w, l);
}
void mainCRTStartup(void) {
    static const Class class = {.proc = proc, .name = L"SizeProbe"};
    if (!RegisterClassW(&class)) ExitProcess(1);
    static const U styles[] = {0x00ca0000, 0x90c80000}; // main window and dialog, both of a fixed size
    int r[4], sw = GetSystemMetrics(0), sh = GetSystemMetrics(1);
    for (U i = 0; i < 2; ++i) {
        H h = CreateWindowExW(0, L"SizeProbe", L"Size", styles[i], 40, 40, 200, 100, 0, 0, 0, 0);
        if (!h) ExitProcess(10 * i + 2);
        if (!SetWindowPos(h, 0, 0, 0, 500, 450, 0x16) || !GetWindowRect(h, r) || r[2] - r[0] != 500 || r[3] - r[1] != 450) ExitProcess(10 * i + 3);
        // The client area and the frame together are the whole window, also for a popup.
        int whole[4];
        if (!GetClientRect(h, whole) || whole[2] >= 500 || whole[3] >= 450) ExitProcess(10 * i + 7);
        if (!AdjustWindowRectEx(whole, styles[i], 0, 0) || whole[2] - whole[0] != 500 || whole[3] - whole[1] != 450) ExitProcess(10 * i + 8);
        if (i) { DestroyWindow(h); continue; }
        if (!SetWindowPos(h, 0, 0, 0, 6000, 6000, 0x16) || !GetClientRect(h, r)) ExitProcess(4);
        if (r[2] < sw / 2 || r[2] > sw || r[3] < sh / 2 || r[3] > sh) ExitProcess(5);
        if (!SetWindowPos(h, 0, 0, 0, 300, 200, 0x16) || !GetWindowRect(h, r) || r[2] - r[0] != 300) ExitProcess(6);
        DestroyWindow(h);
    }
    // A hidden window hears of its new place at once, with the origin of its client area.
    H h = CreateWindowExW(0, L"SizeProbe", L"Move", 0x80c80000, 40, 40, 200, 100, 0, 0, 0, 0);
    int at[2] = {0, 0};
    moves = 0;
    if (!h || !SetWindowPos(h, 0, 180, 160, 200, 100, 0x14) || !ClientToScreen(h, at)) ExitProcess(21);
    if (moves != 1 || (short)last_move != at[0] || (short)(last_move >> 16) != at[1] || at[1] <= 160) ExitProcess(22);
    if (!SetWindowPos(h, 0, 0, 0, 260, 140, 0x16) || moves != 1) ExitProcess(23); // only the size
    DestroyWindow(h);
    ExitProcess(0);
}
