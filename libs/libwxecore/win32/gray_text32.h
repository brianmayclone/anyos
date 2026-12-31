// SPDX-License-Identifier: MIT
// Draw disabled labels with the system gray-text colour. The optional
// application painter uses the requested origin in the caller's DC.
#pragma once
typedef int (__stdcall *GrayPainter32)(u32, intptr_t, int);
u32 __stdcall SetTextColor(u32, u32);
u32 __stdcall GetSysColor(int);
int __stdcall SetViewportOrgEx(u32, int, int, Point *);

int WIN(GrayStringW, 36) GrayStringW(u32 dc, u32 brush, GrayPainter32 paint,
                                     intptr_t data, int n, int x, int y, int width, int height) {
    (void)brush;
    (void)width;
    (void)height;
    if ((!paint && !data) || n < -1 || (n < 0 && !paint)) { SetLastError(87); return 0; }
    const u16 *text = (const u16 *)data;
    if (!n && text) while (text[n]) ++n;
    u32 old = SetTextColor(dc, GetSysColor(17));
    if (old == UINT32_MAX) return 0;
    int ok;
    if (paint) {
        Point previous;
        ok = SetViewportOrgEx(dc, x, y, &previous);
        if (ok) {
            ok = paint(dc, data, n);
            SetViewportOrgEx(dc, previous.x, previous.y, NULL);
        }
    } else ok = TextOutW(dc, x, y, text, n);
    SetTextColor(dc, old);
    return ok;
}
