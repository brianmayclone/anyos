// SPDX-License-Identifier: MIT
// Popup menus of PE32 and PE32+ programs, driven by keys that a timer posts to the
// menu in front. The exit code names the failed check.
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U size, style; void *proc; int extra, window; H instance, icon, cursor, back; const W *menu, *name; H small; } Class;
typedef struct { H window; U message; H w, l; U time; int x, y; } Message;
#define I __declspec(dllimport) __stdcall
I void ExitProcess(U);
I U GetLastError(void);
I unsigned short RegisterClassExW(const Class *);
I H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
I H DefWindowProcW(H, U, H, H);
I int DestroyWindow(H);
I int PeekMessageW(Message *, H, U, U, U);
I int PostMessageW(H, U, H, H);
I H GetForegroundWindow(void);
I H SetTimer(H, H, U, void *);
I int KillTimer(H, H);
I H CreatePopupMenu(void);
I int AppendMenuW(H, U, H, const W *);
I int DestroyMenu(H);
I U GetMenuState(H, U, U);
I int CheckMenuRadioItem(H, U, U, U, U);
I int TrackPopupMenu(H, U, int, int, int, H, const void *);
I int TrackPopupMenuEx(H, U, int, int, H, const void *);
I int EndMenu(void);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

static H owner, sub;
static const U *keys;
static U entered, left, opened, closed, selected, command, end;
static H __stdcall proc(H h, U m, H w, H l) {
    switch (m) {
    case 0x111: command = (U)w; return 0;
    case 0x116: ++entered; return 0;
    case 0x117: ++opened; if (w == sub) opened += 100; return 0;
    case 0x125: ++closed; return 0;
    case 0x11f: selected = (U)w; return 0;
    case 0x212: ++left; return 0;
    case 0x113:
        if (GetForegroundWindow() == owner || !keys) return 0;
        if (*keys) PostMessageW(GetForegroundWindow(), *keys >= 0x1000 ? 0x102 : 0x100, *keys & 0xfff, 0), ++keys;
        else if (end) end = EndMenu() ? 2 : 3;
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}
static int track(H menu, U flags, const U *with) {
    keys = with;
    entered = left = opened = closed = command = 0;
    int got = TrackPopupMenu(menu, flags, 300, 200, 0, owner, 0);
    keys = 0;
    return got;
}
void mainCRTStartup(void) {
    static const W name[] = L"WxePopupProbe";
    Class c = {.size = sizeof c, .proc = proc, .name = name};
    CHECK(1, RegisterClassExW(&c));
    owner = CreateWindowExW(0, name, L"Popup menus", 0x10cf0000, 120, 100, 500, 400, 0, 0, 0, 0);
    CHECK(2, owner && SetTimer(owner, 1, 400, 0));
    H menu = CreatePopupMenu();
    sub = CreatePopupMenu();
    CHECK(3, AppendMenuW(sub, 0, 201, L"&Small") && AppendMenuW(sub, 0, 202, L"&Large"));
    CHECK(4, AppendMenuW(menu, 0, 101, L"&Open\tCtrl+O") && AppendMenuW(menu, 3, 102, L"&Paste"));
    CHECK(5, AppendMenuW(menu, 0x800, 0, 0) && AppendMenuW(menu, 8, 103, L"&Details") && AppendMenuW(menu, 0x10, sub, L"&Icons"));
    CHECK(6, CheckMenuRadioItem(sub, 201, 202, 202, 0) && (GetMenuState(sub, 202, 0) & 8) && !(GetMenuState(sub, 201, 0) & 8));
    CHECK(7, CheckMenuRadioItem(sub, 0, 1, 0, 0x400) && (GetMenuState(sub, 201, 0) & 8) && !(GetMenuState(sub, 202, 0) & 8));
    // Down skips the disabled item and the line.
    CHECK(10, track(menu, 0x100, (U[]){0x28, 0x28, 0x0d, 0}) == 103);
    CHECK(11, entered == 1 && left == 1 && opened == 1 && closed == 1 && !command);
    // Into the submenu and to its last item, by the letter
    CHECK(12, track(menu, 0x100, (U[]){0x26, 0x27, 0x1000 | 'l', 0}) == 202 && opened == 102 && closed == 2);
    // Escape leaves the submenu first.
    CHECK(13, !track(menu, 0x100, (U[]){0x26, 0x27, 0x1b, 0x1b, 0}) && opened == 102 && closed == 2);
    // Without RETURNCMD the command arrives as a message.
    CHECK(14, track(menu, 0, (U[]){0x1000 | 'o', 0}) == 1);
    Message m;
    while (PeekMessageW(&m, 0, 0x111, 0x111, 1)) if (m.w == 101) command = 101;
    CHECK(15, command == 101);
    CHECK(16, track(menu, 0x180, (U[]){0x28, 0x0d, 0}) == 101 && !entered && !left && !opened);
    end = 1;
    CHECK(17, !track(menu, 0x100, (U[]){0x28, 0}) && end == 2 && !EndMenu());
    CHECK(18, !TrackPopupMenuEx(0x1234, 0, 0, 0, owner, 0) && GetLastError() == 1401);
    CHECK(19, !TrackPopupMenuEx(menu, 0, 0, 0, 0x1234, 0) && GetLastError() == 1400);
    KillTimer(owner, 1);
    CHECK(20, DestroyMenu(menu) && DestroyWindow(owner));
    ExitProcess(0);
}
