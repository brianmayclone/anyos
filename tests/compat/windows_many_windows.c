// SPDX-License-Identifier: MIT
// A program with many windows must be able to draw in every one of them.
// Steam keeps a window for each of its menus and has more than a hundred.
// Exits with 0, or the number of the failed step.
#include <windows.h>
enum { COUNT = 200, TOPS = 4 };
static HWND windows[COUNT], tops[TOPS];

static COLORREF color(int i) { return RGB(i, 255 - i, 77); }

int main(void) {
    WNDCLASSA type = {0};
    type.lpfnWndProc = DefWindowProcA;
    type.hInstance = GetModuleHandleA(NULL);
    type.lpszClassName = "ManyWindows";
    if (!RegisterClassA(&type)) return 1;
    for (int i = 0; i < TOPS; ++i) {
        tops[i] = CreateWindowExA(0, "ManyWindows", "Many windows", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50 + i * 30,
                                  50 + i * 30, 460, 300, NULL, NULL, type.hInstance, NULL);
        if (!tops[i]) return 2;
    }
    for (int i = 0; i < COUNT; ++i) {
        windows[i] = CreateWindowExA(0, "ManyWindows", NULL, WS_CHILD | WS_VISIBLE, i % 20 * 22, i / 20 * 22, 20, 20,
                                     tops[i % TOPS], NULL, type.hInstance, NULL);
        if (!windows[i]) return 3;
    }
    for (int i = 0; i < COUNT; ++i) {
        HDC dc = GetDC(windows[i]);
        if (!dc) return 4;
        RECT all = {0, 0, 20, 20};
        HBRUSH brush = CreateSolidBrush(color(i));
        if (!FillRect(dc, &all, brush)) return 5;
        DeleteObject(brush);
        ReleaseDC(windows[i], dc);
    }
    // Each one still has its own picture.
    for (int i = 0; i < COUNT; ++i) {
        HDC dc = GetDC(windows[i]);
        if (!dc || GetPixel(dc, 10, 10) != color(i)) return 6;
        ReleaseDC(windows[i], dc);
    }
    // The places of destroyed windows are used again.
    for (int round = 0; round < 10; ++round)
        for (int i = 0; i < COUNT; ++i) {
            if (!DestroyWindow(windows[i])) return 7;
            windows[i] = CreateWindowExA(0, "ManyWindows", NULL, WS_CHILD, 0, 0, 20, 20, tops[i % TOPS], NULL,
                                         type.hInstance, NULL);
            HDC dc = windows[i] ? GetDC(windows[i]) : NULL;
            if (!dc) return 8;
            SetPixel(dc, 3, 3, color(i));
            if (GetPixel(dc, 3, 3) != color(i)) return 9;
            ReleaseDC(windows[i], dc);
        }
    for (int i = 0; i < TOPS; ++i) DestroyWindow(tops[i]);
    return 0;
}
