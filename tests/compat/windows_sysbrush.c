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
void API ExitProcess(U);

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
    ExitProcess(0);
}
