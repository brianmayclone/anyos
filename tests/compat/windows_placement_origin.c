// SPDX-License-Identifier: MIT
// WINDOWPLACEMENT counts from the corner of the work area, for a tool window
// from that of the screen and for a child from its parent. VLC compares it with
// the place on the screen. GetKeyState sets all upper bits of a key that is down.
// The exit code names the line of the first failed check. PE32 and PE32+.
typedef unsigned U;
#ifdef _M_IX86
#define STD __stdcall
typedef unsigned P;
#else
#define STD
typedef unsigned long long P;
#endif
#define API __declspec(dllimport)
typedef struct { U length, flags, show; int min[2], max[2], r[4]; } Placement;
API P STD CreateWindowExA(U, const char *, const char *, U, int, int, int, int, P, P, P, void *);
API int STD DestroyWindow(P);
API int STD GetWindowRect(P, int *);
API int STD SetWindowPos(P, P, int, int, int, int, U);
API int STD GetWindowPlacement(P, Placement *);
API int STD SetWindowPlacement(P, const Placement *);
API int STD SystemParametersInfoA(U, U, void *, U);
API short STD GetKeyState(int);
API int STD SetKeyboardState(const unsigned char *);
API __declspec(noreturn) void STD ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int work[4];
static void check(P h, int x, int y) {
    Placement p;
    int r[4], after[4];
    p.length = sizeof p;
    CHECK(GetWindowRect(h, r) && GetWindowPlacement(h, &p));
    CHECK(p.r[0] == r[0] - x && p.r[1] == r[1] - y && p.r[2] == r[2] - x && p.r[3] == r[3] - y);
    // Giving it back moves nothing.
    CHECK(SetWindowPlacement(h, &p) && GetWindowRect(h, after));
    for (int i = 0; i < 4; ++i) CHECK(after[i] == r[i]);
}
void STD mainCRTStartup(void) {
    CHECK(SystemParametersInfoA(0x30, 0, work, 0) && work[1] > 0); // the menu bar
    const P h = CreateWindowExA(0, "STATIC", "placement", 0x10cf0000, 100, 120, 400, 300, 0, 0, 0, 0);
    CHECK(h);
    check(h, work[0], work[1]);
    int r[4], c[4];
    CHECK(SetWindowPos(h, 0, 150, 160, 420, 310, 0x14));
    check(h, work[0], work[1]);
    const P tool = CreateWindowExA(0x80, "STATIC", "tool", 0x10c80000, 200, 220, 300, 200, 0, 0, 0, 0);
    CHECK(tool);
    check(tool, 0, 0);
    const P child = CreateWindowExA(0, "BUTTON", "child", 0x50000000, 30, 40, 80, 24, h, 0, 0, 0);
    Placement p;
    p.length = sizeof p;
    CHECK(child && GetWindowRect(child, c) && GetWindowRect(h, r) && GetWindowPlacement(child, &p));
    CHECK(p.r[0] == 30 && p.r[1] == 40 && p.r[2] == 110 && p.r[3] == 64);
#ifndef _M_IX86
    static unsigned char keys[256];
    keys[0x11] = keys[0xa2] = keys['O'] = 0x80;
    CHECK(SetKeyboardState(keys) && (GetKeyState(0x11) & 0xff80) == 0xff80 && GetKeyState(0xa2) & 0x80 && GetKeyState('O') & 0x80);
    keys[0x11] = keys[0xa2] = keys['O'] = 0;
    CHECK(SetKeyboardState(keys) && !(GetKeyState(0x11) & 0xff80) && !(GetKeyState('O') & 0xff80));
#endif
    CHECK(DestroyWindow(tool) && DestroyWindow(h));
    ExitProcess(0);
}
