// SPDX-License-Identifier: MIT
// PE32+: palettes, round regions, widths and mapping, and the parts of GDI
// that WXE does not have. A program that loads those on demand would end at
// the first call, so they fail the way Windows documents it: there are no
// paths, no colour management and no palettes on the screen.
#include "calls64.h"
typedef uint32_t Color;
enum { BAD_HANDLE = 6, UNSUPPORTED = 50, BAD_ARG = 87, CANNOT_COMPLETE = 1003 };
typedef struct { int x, y; u32 count; const u16 *text; u32 flags; Rect box; int *advances; } PolyText;
Handle CreatePalette(const void *);
Handle GetCurrentObject(Handle, u32);
Handle CreateRoundRectRgn(int, int, int, int, int, int);
Handle CreatePolygonRgn(const Point *, int, int);
int CombineRgn(Handle, Handle, Handle, int);
int DeleteObject(Handle);
int GetCharWidth32W(Handle, u32, u32, int *);
int ExtTextOutW(Handle, int, int, u32, const Rect *, const u16 *, u32, const int *);
int GetWindowExtEx(Handle, Point *);
int SetWindowExtEx(Handle, int, int, Point *);

static int is_dc(Handle dc) { return GetCurrentObject(dc, 1) != 0; }
static int lacking(Handle dc, u32 error) { return fail_with(is_dc(dc) ? error : (u32)BAD_HANDLE); }

// ---- palettes ----
// The system colours, a cube of 6 x 6 x 6 colours and greys.
EXPORT Handle CreateHalftonePalette(Handle dc) {
    static const u32 fixed[20] = {0, 0x80, 0x8000, 0x8080, 0x800000, 0x800080, 0x808000, 0xc0c0c0, 0xc0dcc0, 0xf0caa6,
                                  0xf0fbff, 0xa4a0a0, 0x808080, 0xff, 0xff00, 0xffff, 0xff0000, 0xff00ff, 0xffff00, 0xffffff};
    if (dc && !is_dc(dc)) return (Handle)fail_with(BAD_HANDLE);
    u32 spec[257] = {0x300 | 256u << 16}, n = 1;
    for (u32 i = 0; i < 20; ++i) spec[n++] = fixed[i];
    for (u32 i = 0; i < 216; ++i) spec[n++] = i / 36 * 51 << 16 | i / 6 % 6 * 51 << 8 | i % 6 * 51;
    for (u32 i = 1; n < 257; ++i) spec[n++] = i * 12 * 0x010101;
    return CreatePalette(spec);
}
EXPORT int AnimatePalette(Handle palette, u32 first, u32 count, const void *colors) {
    return (void)palette, (void)first, (void)count, (void)colors, fail_with(UNSUPPORTED);
}
EXPORT int ResizePalette(Handle palette, u32 count) { return (void)palette, (void)count, fail_with(UNSUPPORTED); }
EXPORT u32 SetSystemPaletteUse(Handle dc, u32 use) { return (void)use, (u32)lacking(dc, UNSUPPORTED); } // SYSPAL_ERROR

// ---- regions ----
EXPORT Handle CreateEllipticRgn(int l, int t, int r, int b) {
    int w = r > l ? r - l : l - r, h = b > t ? b - t : t - b;
    return CreateRoundRectRgn(l, t, r, b, w, h);
}
EXPORT Handle CreateEllipticRgnIndirect(const Rect *r) {
    return r ? CreateEllipticRgn(r->left, r->top, r->right, r->bottom) : (Handle)fail_with(BAD_ARG);
}
EXPORT Handle CreatePolyPolygonRgn(const Point *p, const int *counts, int n, int mode) {
    if (!p || !counts || n < 1 || (mode != 1 && mode != 2)) return (Handle)fail_with(BAD_ARG);
    if (n > 1 && mode == 2) return (Handle)fail_with(UNSUPPORTED); // the direction of each part would count
    Handle all = CreatePolygonRgn(p, counts[0], mode);
    for (int i = 1; i < n && all; ++i) {
        p += counts[i - 1];
        Handle one = CreatePolygonRgn(p, counts[i], mode);
        int ok = one && CombineRgn(all, all, one, 3); // RGN_XOR, as ALTERNATE counts edges
        if (one) DeleteObject(one);
        if (!ok) DeleteObject(all), all = 0;
    }
    return all;
}
EXPORT int GetMetaRgn(Handle dc, Handle region) { return (void)region, is_dc(dc) ? 0 : fail_with(BAD_HANDLE); } // none
EXPORT u32 GetBoundsRect(Handle dc, Rect *out, u32 flags) {
    (void)flags;
    if (!out || !is_dc(dc)) return (u32)fail_with(BAD_ARG);
    *out = (Rect){0, 0, 0, 0};
    return 1; // DCB_RESET, nothing is collected
}
EXPORT u32 SetBoundsRect(Handle dc, const Rect *box, u32 flags) {
    (void)box;
    if (!is_dc(dc)) return (u32)fail_with(BAD_HANDLE);
    return flags & 4 ? (u32)fail_with(UNSUPPORTED) : 1 | 8; // DCB_ENABLE cannot be done; reset and disabled
}

// ---- text ----
EXPORT int GetCharWidthFloatW(Handle dc, u32 first, u32 last, float *out) {
    if (!out || last < first || last > 0xffff) return fail_with(BAD_ARG);
    for (u32 c = first; c <= last; ++c) {
        int width;
        if (!GetCharWidth32W(dc, c, c, &width)) return 0;
        out[c - first] = (float)width / 16; // documented as sixteenths
    }
    return 1;
}
EXPORT int PolyTextOutW(Handle dc, const PolyText *list, int count) {
    if (!list && count) return fail_with(BAD_ARG);
    for (int i = 0; i < count; ++i) {
        const PolyText *t = list + i;
        if (!ExtTextOutW(dc, t->x, t->y, t->flags, &t->box, t->text, t->count, t->advances)) return 0;
    }
    return 1;
}
EXPORT u32 GetFontLanguageInfo(Handle dc) { return is_dc(dc) ? 0 : (u32)fail_with(BAD_HANDLE) | 0x8000; } // GCP_ERROR
EXPORT int GetRasterizerCaps(u16 *out, u32 bytes) {
    if (!out || bytes < 6) return fail_with(BAD_ARG);
    out[0] = 6, out[1] = 1 | 2, out[2] = 0x409; // TrueType is there and on
    return 1;
}
EXPORT u32 GetCharacterPlacementA(Handle dc, const char *text, int count, int most, void *out, u32 flags) {
    return (void)text, (void)count, (void)most, (void)out, (void)flags, (u32)lacking(dc, UNSUPPORTED);
}

// ---- mapping ----
static int scale(int value, int by, int part, int *out) {
    int64_t v = (int64_t)value * by / part;
    return *out = (int)v, v && v == (int)v;
}
EXPORT int ScaleWindowExtEx(Handle dc, int xn, int xd, int yn, int yd, Point *old) {
    Point at;
    if (!GetWindowExtEx(dc, &at)) return 0;
    if (old) *old = at;
    if (!xd || !yd || !scale(at.x, xn, xd, &at.x) || !scale(at.y, yn, yd, &at.y)) return fail_with(BAD_ARG);
    return SetWindowExtEx(dc, at.x, at.y, NULL);
}
EXPORT int CancelDC(Handle dc) { return is_dc(dc) || fail_with(BAD_HANDLE); } // drawing is done when a call returns

// ---- paths ----
#define NO_PATH(name) \
    EXPORT int name(Handle dc) { return lacking(dc, CANNOT_COMPLETE); }
EXPORT int BeginPath(Handle dc) { return lacking(dc, UNSUPPORTED); }
NO_PATH(EndPath)
NO_PATH(AbortPath)
NO_PATH(CloseFigure)
NO_PATH(FlattenPath)
NO_PATH(WidenPath)
NO_PATH(StrokePath)
NO_PATH(FillPath)
NO_PATH(StrokeAndFillPath)
EXPORT Handle PathToRegion(Handle dc) { return (Handle)lacking(dc, CANNOT_COMPLETE); }
EXPORT int SelectClipPath(Handle dc, int mode) { return (void)mode, lacking(dc, CANNOT_COMPLETE); }
EXPORT int GetPath(Handle dc, Point *points, uint8_t *kinds, int count) {
    return (void)points, (void)kinds, (void)count, lacking(dc, CANNOT_COMPLETE) - 1;
}

// ---- pictures ----
EXPORT int ExtFloodFill(Handle dc, int x, int y, Color color, u32 kind) {
    return (void)x, (void)y, (void)color, (void)kind, lacking(dc, UNSUPPORTED);
}
EXPORT int PlgBlt(Handle dc, const Point *to, Handle from, int x, int y, int w, int h, Handle mask, int mx, int my) {
    (void)to, (void)from, (void)x, (void)y, (void)w, (void)h, (void)mask, (void)mx, (void)my;
    return lacking(dc, UNSUPPORTED);
}
EXPORT int GetColorAdjustment(Handle dc, u16 *out) {
    static const u16 plain[12] = {24, 0, 0, 10000, 10000, 10000, 0, 10000, 0, 0, 0, 0};
    if (!out || !is_dc(dc)) return fail_with(BAD_ARG);
    __builtin_memcpy(out, plain, sizeof plain);
    return 1;
}
EXPORT int SetColorAdjustment(Handle dc, const void *values) { return (void)values, lacking(dc, UNSUPPORTED); }
EXPORT Handle GetMetaFileW(const u16 *name) { return (void)name, (Handle)fail_with(UNSUPPORTED); }
EXPORT Handle CreateMetaFileA(const char *name) { return (void)name, (Handle)fail_with(UNSUPPORTED); }
EXPORT Handle CopyMetaFileA(Handle file, const char *name) { return (void)file, (void)name, (Handle)fail_with(UNSUPPORTED); }
EXPORT int PlayMetaFile(Handle dc, Handle file) { return (void)file, lacking(dc, UNSUPPORTED); }

// ---- printers and drivers ----
EXPORT Handle ResetDCW(Handle dc, const void *mode) { return (void)mode, (Handle)lacking(dc, UNSUPPORTED); }
EXPORT int DrawEscape(Handle dc, int escape, int bytes, const char *in) {
    (void)bytes, (void)in;
    return escape == 8 ? 0 : lacking(dc, UNSUPPORTED); // QUERYESCSUPPORT: not supported
}
EXPORT int D3DKMTCheckOcclusion(const void *which) { return which ? 0 : (int)0xc000000d; } // what is hidden is not told

// ---- colour management ----
enum { ICM_OFF = 1, ICM_QUERY = 3, ICM_DONE_OUTSIDE = 4 };
EXPORT int SetICMMode(Handle dc, int mode) {
    if (!is_dc(dc)) return fail_with(BAD_HANDLE);
    return mode == ICM_OFF || mode == ICM_QUERY || mode == ICM_DONE_OUTSIDE ? ICM_OFF : fail_with(UNSUPPORTED);
}
EXPORT int EnumICMProfilesW(Handle dc, void *each, intptr_t own) { return (void)each, (void)own, lacking(dc, UNSUPPORTED); }
EXPORT int SetICMProfileW(Handle dc, const u16 *name) { return (void)name, lacking(dc, UNSUPPORTED); }
EXPORT Handle CreateColorSpaceW(const void *space) { return (void)space, (Handle)fail_with(UNSUPPORTED); }
EXPORT Handle SetColorSpace(Handle dc, Handle space) { return (void)space, (Handle)lacking(dc, UNSUPPORTED); }
EXPORT int DeleteColorSpace(Handle space) { return (void)space, fail_with(BAD_HANDLE); }
EXPORT int GetLogColorSpaceW(Handle space, void *out, u32 bytes) { return (void)space, (void)out, (void)bytes, fail_with(BAD_HANDLE); }
EXPORT int CheckColorsInGamut(Handle dc, void *colors, void *out, u32 count) {
    return (void)colors, (void)out, (void)count, lacking(dc, UNSUPPORTED);
}
EXPORT int ColorCorrectPalette(Handle dc, Handle palette, u32 first, u32 count) {
    return (void)palette, (void)first, (void)count, lacking(dc, UNSUPPORTED);
}
EXPORT int ColorMatchToTarget(Handle dc, Handle target, u32 action) { return (void)target, (void)action, lacking(dc, UNSUPPORTED); }
EXPORT int GetDeviceGammaRamp(Handle dc, void *out) { return (void)out, lacking(dc, UNSUPPORTED); }
EXPORT int SetDeviceGammaRamp(Handle dc, const void *ramp) { return (void)ramp, lacking(dc, UNSUPPORTED); }
