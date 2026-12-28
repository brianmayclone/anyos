// SPDX-License-Identifier: MIT
// Font families and fonts of the GDI+ flat API, shared by its source files.
#ifndef WXE_GDIPLUS_FONT_H
#define WXE_GDIPLUS_FONT_H
#include "gdiplus_types.h"

enum { BOLD = 1, ITALIC = 2, UNDERLINE = 4, STRIKEOUT = 8 };
enum { WORLD, DISPLAY, PIXEL, POINT, INCH, DOCUMENT, MILLIMETER };
typedef struct {
    int height, width, escapement, orientation, weight;
    uint8_t italic, underline, strikeout, charset, output, clip, quality, pitch;
    u16 face[32];
} LogicalFont;
_Static_assert(sizeof(LogicalFont) == 92, "LOGFONTW");
typedef struct {
    u16 name[32];
    int em, ascent, descent, spacing; // in units of the design
#ifdef _M_ARM64
    const void *face;
#endif
} FontFamily;
#ifdef _M_ARM64
const void *wxe_face_new(const void *, size_t);
void wxe_face_keep(const void *);
void wxe_face_drop(const void *);
#endif
typedef struct {
    FontFamily family;
    float size;
    int style, unit;
    uint8_t charset;
} Font;
// The font for GDI at the resolution of the graphics object, or of the screen
// without one. The caller deletes it.
uintptr_t gdip_gdi_font(const Font *font, const Graphics *g);
float gdip_font_pixels(const Font *font, float dpi);
int gdip_round(float value);
#endif
