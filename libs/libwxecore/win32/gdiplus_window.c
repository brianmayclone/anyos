// SPDX-License-Identifier: MIT
// GDI+ graphics objects of windows and the screen, and their resolution.
#include "dispatcher.h"
#include "gdiplus_types.h"
#include "gdiplus/emfplus.h"

uintptr_t __stdcall GetDC(uintptr_t window);
int __stdcall ReleaseDC(uintptr_t window, uintptr_t dc);
int __stdcall GetDeviceCaps(uintptr_t dc, int cap);
uintptr_t __stdcall CreateHalftonePalette(uintptr_t dc);
enum { LOGPIXELSX = 88, LOGPIXELSY = 90 };

int WIN(GdipCreateFromHWND, 8) GdipCreateFromHWND(uintptr_t window, Graphics **out) {
    if (!out) return INVALID;
    *out = NULL;
    uintptr_t dc = GetDC(window); // no window: the screen
    if (!dc) return INVALID;
    int status = GdipCreateFromHDC(dc, out);
    if (status) {
        ReleaseDC(window, dc);
        return status;
    }
    (*out)->window = window;
    (*out)->window_dc = dc;
    return OK;
}
// The display is sRGB, so color management changes nothing.
int WIN(GdipCreateFromHWNDICM, 8) GdipCreateFromHWNDICM(uintptr_t window, Graphics **out) {
    return GdipCreateFromHWND(window, out);
}
void gdip_release_window(const Graphics *g) {
    if (g->window_dc) ReleaseDC(g->window, g->window_dc);
}

static int resolution(const Graphics *g, int cap, float *out) {
    if (!g || !out) return INVALID;
    if (g->borrowed) return BUSY;
    if (GP_META(g)) {
        *out = cap == LOGPIXELSX ? GP_META(g)->dpi_x : GP_META(g)->dpi_y;
        return OK;
    }
    uintptr_t dc = g->dc ? g->dc : g->window_dc;
    int dpi = dc ? GetDeviceCaps(dc, cap) : 0;
    *out = (float)(dpi ? dpi : 96); // bitmaps have the default resolution
    return OK;
}
int WIN(GdipGetDpiX, 8) GdipGetDpiX(const Graphics *g, float *out) { return resolution(g, LOGPIXELSX, out); }
int WIN(GdipGetDpiY, 8) GdipGetDpiY(const Graphics *g, float *out) { return resolution(g, LOGPIXELSY, out); }

// The caller deletes the palette. Windows Forms asks for it before it paints.
uintptr_t WIN(GdipCreateHalftonePalette, 0) GdipCreateHalftonePalette(void) { return CreateHalftonePalette(0); }
