// SPDX-License-Identifier: MIT
// WM_PRINT: a window and its children draw themselves into the device context
// of the caller. The frame belongs to the desktop and is not drawn.
#include "dispatcher.h"
#include "print_window.h"
int __stdcall IsWindowVisible(uintptr_t);
int __stdcall GetClientRect(uintptr_t, int *);
uintptr_t __stdcall GetWindow(uintptr_t, u32);
uintptr_t __stdcall SendMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
int __stdcall MapWindowPoints(uintptr_t, uintptr_t, int *, u32);
int __stdcall SaveDC(uintptr_t);
int __stdcall RestoreDC(uintptr_t, int);
int __stdcall OffsetViewportOrgEx(uintptr_t, int, int, int *);
int __stdcall IntersectClipRect(uintptr_t, int, int, int, int);
enum { CHECKVISIBLE = 1, CLIENT = 4, ERASEBKGND = 8, CHILDREN = 16 };
enum { FIRST = 0, LAST = 1, PREVIOUS = 3, CHILD = 5 };

void wxe_print_window(uintptr_t h, uintptr_t dc, u32 flags) {
    if ((flags & CHECKVISIBLE) && !IsWindowVisible(h)) return;
    if (flags & ERASEBKGND) SendMessageW(h, 0x14, dc, 0);
    if (flags & CLIENT) SendMessageW(h, 0x318, dc, flags); // WM_PRINTCLIENT
    if (!(flags & CHILDREN)) return;
    uintptr_t child = GetWindow(h, CHILD);
    if (child) child = GetWindow(child, LAST);
    for (; child; child = GetWindow(child, PREVIOUS)) { // the lowest one first
        int area[4];
        if (!IsWindowVisible(child) || !GetClientRect(child, area)) continue;
        MapWindowPoints(child, h, area, 2);
        const int saved = SaveDC(dc);
        OffsetViewportOrgEx(dc, area[0], area[1], NULL);
        IntersectClipRect(dc, 0, 0, area[2] - area[0], area[3] - area[1]);
        SendMessageW(child, 0x317, dc, flags);
        RestoreDC(dc, saved);
    }
}
