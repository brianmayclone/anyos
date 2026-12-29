// SPDX-License-Identifier: MIT
// Objects of the GDI+ flat API, shared by its source files.
#ifndef WXE_GDIPLUS_TYPES_H
#define WXE_GDIPLUS_TYPES_H
#include "gdiplus/objects.h"
enum { OK, FAILURE, INVALID, NO_MEMORY, BUSY, UNSUPPORTED = 6, NO_FAMILY = 14, NO_STYLE, NOT_TRUETYPE, VERSION, UNINITIALIZED };
enum { RGB32 = 0x22009, ARGB32 = 0x26200a, MAX_SIDE = 8192 };
typedef struct {
    int width, height, pitch;
    u32 *pixels;
    int owns, busy, rgb;
    void *locked;
    float dpi_x, dpi_y; // 0 for the resolution of the screen
    int format;         // what the program asked for, 0 for ARGB32 or RGB32
    int raw;            // the kind of file it came from, see image_info.c
    struct Metafile *meta; // then there are no pixels, see emfplus.h
    u32 *palette;       // flags, count and up to 256 colors, see image_palette.c
    u8 *converted;      // rows of a lock in another format
} Bitmap;
typedef struct {
    Bitmap *target;
    uintptr_t dc, borrowed;
    uintptr_t scratch;
    u32 *bits;
#ifndef _M_IX86
    int saved;
#endif
    State state;
    // A DC without pixels of its own, such as the one of the screen, gets a
    // small private target. Metrics work as usual, drawing has no effect.
    int private_target;
    uintptr_t window, window_dc; // from GdipCreateFromHWND, released at the end
} Graphics;
int gp_image_dc(Graphics *g, uintptr_t *out);
int gp_release_image_dc(Graphics *g);
int gdip_active(void); // whether GdiplusStartup holds
int WIN(GdipCreateFromHDC, 8) GdipCreateFromHDC(uintptr_t dc, Graphics **out);
// Called for every graphics object that goes away.
void gdip_release_window(const Graphics *g);
#endif
