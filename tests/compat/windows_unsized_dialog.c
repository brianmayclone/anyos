// SPDX-License-Identifier: MIT
// A dialog window that starts hidden and without a size, takes controls and
// gets its size afterwards. One control uses a class with the name of a rich
// edit control that the program registers itself. The exit code names the check.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport)
typedef struct { U size, style; H proc; int class_extra, window_extra; H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
typedef struct { int l, t, r, b; } Rect;
API U GetLastError(void);
API H GetModuleHandleW(const W *);
API _Noreturn void ExitProcess(U);
API uint16_t RegisterClassExW(const Class *);
API int UnregisterClassW(const W *, H);
API H CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API H CreateWindowExA(U, const char *, const char *, U, int, int, int, int, H, H, H, void *);
API int DestroyWindow(H);
API int SetWindowPos(H, H, int, int, int, int, U);
API int ShowWindow(H, int);
API int IsWindowVisible(H);
API int GetClientRect(H, Rect *);
API H GetParent(H);
API intptr_t DefWindowProcW(H, U, H, H);
API intptr_t SendMessageW(H, U, H, H);
API int GetWindowTextW(H, W *, int);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
enum { MINE = 0x8123, GLOBAL = 0x4000 };
static H last_child;

static intptr_t dialog(H h, U m, H w, H l) { return DefWindowProcW(h, m, w, l); }
static intptr_t rich(H h, U m, H w, H l) {
    if (m == 1) last_child = h;
    return m == MINE ? 77 : DefWindowProcW(h, m, w, l);
}

void mainCRTStartup(void) {
    H self = GetModuleHandleW(0);
    Class c = {sizeof c, 0, (H)dialog, 0, 0, self, 0, 0, 6, 0, L"UnsizedDialog", 0};
    CHECK(1, RegisterClassExW(&c));
    H top = CreateWindowExW(0x401, c.name, L"Later", 0x80c80000, 20, 20, 0, 0, 0, 0, self, 0);
    CHECK(2, top && !IsWindowVisible(top));

    // Without a class of the program the name belongs to the simple control.
    H plain = CreateWindowExW(0, L"RichEdit20W", L"text", 0x44000000, 0, 0, 50, 20, top, 5, self, 0);
    CHECK(3, plain && !SendMessageW(plain, MINE, 0, 0) && DestroyWindow(plain));
    Class r = {sizeof r, GLOBAL | 8, (H)rich, 0, 8, self, 0, 0, 0, 0, L"RichEdit20W", 0};
    CHECK(4, RegisterClassExW(&r));
    H wide = CreateWindowExW(0, L"RichEdit20W", 0, 0x44000088, 0, 0, 0, 0, top, 0, self, 0);
    CHECK(5, wide && last_child == wide && GetParent(wide) == top && SendMessageW(wide, MINE, 0, 0) == 77);
    H narrow = CreateWindowExA(0, "RICHEDIT20W", 0, 0x44000088, 0, 0, 0, 0, top, 0, self, 0);
    CHECK(6, narrow && narrow != wide && last_child == narrow && SendMessageW(narrow, MINE, 0, 0) == 77);

    Rect area;
    CHECK(7, SetWindowPos(top, 0, 100, 100, 420, 300, 0x14)); // no order, not activated
    CHECK(8, GetClientRect(top, &area) && area.r > 380 && area.r <= 420 && area.b > 220 && area.b <= 300);
    CHECK(9, SetWindowPos(wide, 0, 10, 12, 200, 40, 0x14) && GetClientRect(wide, &area) && area.r == 200 && area.b == 40);
    ShowWindow(top, 1);
    CHECK(10, IsWindowVisible(top));
    W text[8];
    CHECK(11, GetWindowTextW(top, text, 8) == 5 && text[0] == 'L');
    // A window without a title bar and a size stays what it was: a hidden receiver
    H sink = CreateWindowExW(0, c.name, 0, 0x80000000, 0, 0, 0, 0, 0, 0, self, 0);
    CHECK(12, sink && GetClientRect(sink, &area) && !area.r && !area.b && DestroyWindow(sink));
    CHECK(13, DestroyWindow(top) && !SendMessageW(wide, MINE, 0, 0));
    CHECK(14, UnregisterClassW(L"RichEdit20W", self));
    ExitProcess(0);
}
