// SPDX-License-Identifier: MIT
// DrawText measures before a program has a window, in memory and on hidden
// controls. The exit code is 0 or the number of the line.
#include <stdint.h>
typedef uint32_t U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U style; H(__stdcall *proc)(H, U, H, H); int cls, wnd; H inst, icon, cursor, brush; const W *menu, *name; } WC;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(U);
API(H) GetModuleHandleW(const W *);
API(W) RegisterClassW(const WC *);
API(H) CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *);
API(H) DefWindowProcW(H, U, H, H);
API(H) GetDC(H);
API(H) CreateCompatibleDC(H);
API(int) DrawTextW(H, const W *, int, int *, U);
#define CHECK(ok) do { if (!(ok)) ExitProcess(__LINE__); } while (0)

static void measure(H dc) {
    static const int widths[] = {400, 0};
    CHECK(dc);
    for (int i = 0; i < 2; ++i) {
        // DT_CALCRECT | DT_NOCLIP | DT_WORDBREAK | DT_WORD_ELLIPSIS
        int r[4] = {17, 3, 17 + widths[i], 3}, height = DrawTextW(dc, L"Shortcut", 8, r, 0x40510);
        CHECK(height >= 8 && height <= 64);
        CHECK(r[0] == 17 && r[1] == 3 && r[3] == 3 + height && r[2] > 17 + 20 && r[2] < 17 + 200);
    }
    int one[4] = {0}, two[4] = {0};
    CHECK(DrawTextW(dc, L"One", 3, one, 0x400) && DrawTextW(dc, L"One\r\nTwo", 8, two, 0x400));
    CHECK(two[3] > one[3] && two[3] <= 3 * one[3]);
    // Programs made with Lazarus measure in a rectangle of 10000 by 10000,
    // also texts that are still empty.
    int wide[4] = {0, 0, 10000, 10000}, none[4] = {5, 6, 10000, 10000};
    CHECK(DrawTextW(dc, L"One", 3, wide, 0x460) == one[3] && wide[2] == one[2] && wide[3] == one[3]);
    CHECK(DrawTextW(dc, L"", 0, none, 0x460) >= 8 && none[2] == 5 && none[3] > 6 && none[3] <= 70);
    none[2] = none[3] = 10000;
    CHECK(DrawTextW(dc, L"", -1, none, 0x440) >= 8 && none[2] == 5 && none[3] == 6);
}

void mainCRTStartup(void) {
    H instance = GetModuleHandleW(0);
    measure(CreateCompatibleDC(0));
    WC c = {.proc = DefWindowProcW, .inst = instance, .name = L"Measure"};
    CHECK(RegisterClassW(&c));
    H main = CreateWindowExW(0, c.name, L"", 0x84ca0000, 300, 300, 0, 0, 0, 0, instance, 0); // without a size
    CHECK(main);
    measure(CreateCompatibleDC(0));
    H top = CreateWindowExW(0, c.name, L"", 0x00cf0000, 60, 60, 300, 200, main, 0, instance, 0);
    H list = CreateWindowExW(0, L"LISTBOX", L"", 0x40210151, 0, 0, 200, 90, top, 0, instance, 0);
    CHECK(top && list);
    measure(GetDC(list));
    measure(CreateCompatibleDC(0));
    ExitProcess(0);
}
