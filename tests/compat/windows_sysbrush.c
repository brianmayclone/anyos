// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
H API GetSysColorBrush(int);
U API GetSysColor(int);
H API GetDC(H);
int API ReleaseDC(H, H);
H API SelectObject(H, H);
int API GetObjectW(H, int, void *);
int API DeleteObject(H);
void API ColorRGBToHLS(U, uint16_t *, uint16_t *, uint16_t *);
U API ColorHLSToRGB(uint16_t, uint16_t, uint16_t);
void API ExitProcess(U);

static void check_colors(void) {
    // Primary and secondary hues in COLORREF order.
    static const U wheel[] = {0x0000ff, 0x00ffff, 0x00ff00, 0xffff00, 0xff0000, 0xff00ff};
    uint16_t h, l, s;
    for (U i = 0; i < 6; ++i) {
        ColorRGBToHLS(wheel[i], &h, &l, &s);
        if (h != i * 40 || l != 120 || s != 240 ||
            ColorHLSToRGB(h, l, s) != wheel[i]) ExitProcess(14);
    }
    ColorRGBToHLS(0x444444, &h, &l, &s);
    if (l != 64 || s || ColorHLSToRGB(h, l, s) != 0x444444) ExitProcess(15);
    ColorRGBToHLS(0x332211, &h, &l, &s);
    if (h != 140 || l != 32 || s != 120 || ColorHLSToRGB(h, l, s) != 0x332211 ||
        ColorHLSToRGB(240, 120, 240) != wheel[0]) ExitProcess(16);
}

void mainCRTStartup(void) {
    struct { U style, color; H hatch; } brush;
    H window = GetSysColorBrush(5);
    if (!window || window != GetSysColorBrush(5) || window == GetSysColorBrush(8) ||
        GetSysColorBrush(-1) || GetSysColorBrush(31)) ExitProcess(10);
    if (GetObjectW(window, sizeof brush, &brush) != sizeof brush || brush.style ||
        brush.color != GetSysColor(5) || brush.hatch) ExitProcess(11);
    H dc = GetDC(0);
    H old = SelectObject(dc, window);
    if (!dc || !old || SelectObject(dc, old) != window || !ReleaseDC(0, dc)) ExitProcess(12);
    DeleteObject(window);
    if (GetObjectW(window, sizeof brush, &brush) != sizeof brush ||
        brush.color != GetSysColor(5)) ExitProcess(13);
    check_colors();
    ExitProcess(0);
}
