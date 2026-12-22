// SPDX-License-Identifier: MIT
// PE32 GDI state stack on two independent memory DCs. No window required.
#include <stdint.h>
typedef uint32_t H;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(H);
API H CreateCompatibleDC(H);
API H CreateCompatibleBitmap(H, int, int);
API int DeleteDC(H);
API H SelectObject(H, H);
API H GetCurrentObject(H, unsigned);
API int DeleteObject(H);
API int SaveDC(H);
API int RestoreDC(H, int);
API H SetTextColor(H, H);
API H SetBkColor(H, H);
API int SetBkMode(H, int);

enum { BITMAP = 7, RED = 0xff, GREEN = 0xff00, BLUE = 0xff0000 };

static void check(H dc, H bitmap, H text, H bg, int mode, H code) {
    // Reapplying the same settings exposes the previous values.
    if (GetCurrentObject(dc, BITMAP) != bitmap || SetTextColor(dc, text) != text ||
        SetBkColor(dc, bg) != bg || SetBkMode(dc, mode) != mode) ExitProcess(code);
}

void mainCRTStartup(void) {
    H dc = CreateCompatibleDC(0), other = CreateCompatibleDC(0);
    if (!dc || !other || dc == other) ExitProcess(10);
    if (SaveDC(0) || RestoreDC(0, -1) || RestoreDC(dc, -1)) ExitProcess(11);
    H a = CreateCompatibleBitmap(dc, 8, 8), b = CreateCompatibleBitmap(dc, 4, 4);
    if (!a || !b || a == b) ExitProcess(12);
    H stock = SelectObject(dc, a);
    if (!stock || SetTextColor(dc, RED) == UINT32_MAX ||
        SetBkColor(dc, BLUE) == UINT32_MAX || !SetBkMode(dc, 1)) ExitProcess(13);
    int first = SaveDC(dc);
    if (first != 1 || SelectObject(dc, b) != a || SetTextColor(dc, GREEN) != RED ||
        SetBkColor(dc, RED) != BLUE || SetBkMode(dc, 2) != 1) ExitProcess(14);
    int second = SaveDC(dc);
    if (second != 2 || SelectObject(dc, stock) != b) ExitProcess(15);
    SetTextColor(dc, BLUE);
    SetBkColor(dc, GREEN);
    SetBkMode(dc, 1);

    // Saved selections stay alive even after the active bitmap changes.
    if (DeleteObject(a) || DeleteObject(b)) ExitProcess(16);
    if (RestoreDC(other, first) || RestoreDC(dc, 0) || RestoreDC(dc, second + 1) ||
        RestoreDC(dc, -3) || RestoreDC(dc, INT32_MIN)) ExitProcess(17);
    check(dc, stock, BLUE, GREEN, 1, 18);
    if (!RestoreDC(dc, -1) || RestoreDC(dc, second)) ExitProcess(19);
    check(dc, b, GREEN, RED, 2, 20);

    // Absolute restore also consumes all newer levels.
    if (SaveDC(dc) != second || SelectObject(dc, stock) != b ||
        !RestoreDC(dc, first) || RestoreDC(dc, -1)) ExitProcess(21);
    check(dc, a, RED, BLUE, 1, 22);
    if (DeleteObject(a) || !DeleteObject(b)) ExitProcess(23);

    // Relative restore across two levels, saving the same bitmap twice.
    if (SaveDC(dc) != first || SetTextColor(dc, BLUE) != RED ||
        SaveDC(dc) != second || SelectObject(dc, stock) != a ||
        !RestoreDC(dc, -2) || RestoreDC(dc, first)) ExitProcess(24);
    check(dc, a, RED, BLUE, 1, 25);

    // Deleting a DC must free the selections retained by unpopped saves.
    if (SaveDC(dc) != first || SelectObject(dc, stock) != a ||
        !DeleteDC(dc) || !DeleteObject(a) || !DeleteDC(other)) ExitProcess(26);
    ExitProcess(0);
}
