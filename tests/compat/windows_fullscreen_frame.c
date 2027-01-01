// SPDX-License-Identifier: MIT
// A window with a frame becomes a full screen popup the way Qt does it: the
// style changes, then SetWindowPos with SWP_FRAMECHANGED covers the monitor.
// Afterwards the client area is the whole monitor, WM_SIZE says so too, and the
// way back restores both. The exit code names the line of the first failed
// check. PE32 and PE32+.
typedef unsigned U;
#ifdef _M_IX86
#define STD __stdcall
typedef unsigned P;
#define SetWindowLongPtrA SetWindowLongA
#else
#define STD
typedef unsigned long long P;
#endif
#define API __declspec(dllimport)
typedef struct { U style; P(STD *proc)(P, U, P, P); int extra, more; P instance, icon, cursor, brush; const char *menu, *name; } Class;
typedef struct { P h; U msg; P w, l; U time; int x, y; U pad; } Msg;
API unsigned short STD RegisterClassA(const Class *);
API P STD CreateWindowExA(U, const char *, const char *, U, int, int, int, int, P, P, P, void *);
API P STD DefWindowProcA(P, U, P, P);
API int STD PeekMessageA(Msg *, P, U, U, U);
API P STD DispatchMessageA(const Msg *);
API P STD SetWindowLongPtrA(P, int, P);
API int STD SetWindowPos(P, P, int, int, int, int, U);
API int STD GetWindowRect(P, int *);
API int STD GetClientRect(P, int *);
API int STD GetSystemMetrics(int);
API int STD DestroyWindow(P);
API void STD Sleep(U);
API __declspec(noreturn) void STD ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static U size;
static P STD proc(P h, U m, P w, P l) {
    if (m == 5) size = (U)l;
    return DefWindowProcA(h, m, w, l);
}
static void settle(void) {
    Msg m;
    for (int i = 0; i < 40; ++i, Sleep(10))
        while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m);
}
void STD mainCRTStartup(void) {
    static const Class c = {.proc = proc, .name = "fullscreen frame"};
    const int sw = GetSystemMetrics(0), sh = GetSystemMetrics(1);
    int before[4], r[4], inside[4];
    CHECK(RegisterClassA(&c));
    const P h = CreateWindowExA(0, c.name, "frame", 0x16cf0000, 100, 120, 500, 300, 0, 0, 0, 0);
    CHECK(h);
    settle();
    CHECK(GetWindowRect(h, before) && GetClientRect(h, inside) && inside[2] < 500 && inside[3] < 300);
    const U framed = size;
    CHECK(framed == ((U)inside[2] | (U)inside[3] << 16));
    // The second time two points too high, as Godot does it. The program sees what it asked for.
    for (int round = 0; round < 2; ++round) {
        const int high = sh + 2 * round;
        SetWindowLongPtrA(h, -16, 0x96000000);
        CHECK(SetWindowPos(h, 0, 0, 0, sw, high, 0x230));
        CHECK(GetClientRect(h, inside) && inside[2] == sw && inside[3] == high);
        settle();
        CHECK(GetWindowRect(h, r) && !r[0] && !r[1] && r[2] == sw && r[3] == high);
        CHECK(GetClientRect(h, inside) && inside[2] == sw && inside[3] == high);
        CHECK(size == ((U)sw | (U)high << 16));
        SetWindowLongPtrA(h, -16, 0x16cf0000);
        CHECK(SetWindowPos(h, 0, before[0], before[1], before[2] - before[0], before[3] - before[1], 0x230));
        settle();
        CHECK(GetWindowRect(h, r) && r[0] == before[0] && r[1] == before[1] && r[2] == before[2] && r[3] == before[3]);
        CHECK(size == framed);
    }
    CHECK(DestroyWindow(h));
    ExitProcess(0);
}
