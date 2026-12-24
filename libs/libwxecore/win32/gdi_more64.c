// SPDX-License-Identifier: MIT
// PE32+: frames of regions, masked copies, states of drawn items.
#include "calls64.h"

typedef struct { u32 size; int width, height; u16 planes, bits; u32 compression, bytes; int unused[4]; } BitmapHeader;
int SaveDC(Handle);
int RestoreDC(Handle, int);
int ExtSelectClipRgn(Handle, Handle, int);
int OffsetRgn(Handle, int, int);
int CombineRgn(Handle, Handle, Handle, int);
int GetRgnBox(Handle, Rect *);
Handle CreateRectRgn(int, int, int, int);
int SetRectRgn(Handle, int, int, int, int);
int DeleteObject(Handle);
int FillRect(Handle, const Rect *, Handle);
Handle WindowFromDC(Handle);
Handle CreateCompatibleDC(Handle);
Handle CreateDIBSection(Handle, const void *, u32, void **, Handle, u32);
Handle SelectObject(Handle, Handle);
int DeleteDC(Handle);
int BitBlt(Handle, int, int, int, int, Handle, int, int, u32);
int DrawTextW(Handle, const u16 *, int, Rect *, u32);
int DrawIconEx(Handle, int, int, Handle, int, int, u32, Handle, u32);
u32 SetTextColor(Handle, u32);
int SetBkMode(Handle, int);
DISPATCH_IMPORT int ClientToScreen(Handle, Point *);
DISPATCH_IMPORT int GetClientRect(Handle, Rect *);

EXPORT int FrameRgn(Handle dc, Handle region, Handle brush, int w, int h) {
    static const signed char moves[4][2] = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
    Rect box;
    if (!brush || w <= 0 || h <= 0 || !GetRgnBox(region, &box)) return fail_with(87);
    Handle inner = CreateRectRgn(0, 0, 0, 0), moved = CreateRectRgn(0, 0, 0, 0);
    int ok = inner && moved && CombineRgn(inner, region, 0, 5); // RGN_COPY
    for (unsigned i = 0; i < 4 && ok; ++i) {
        CombineRgn(moved, region, 0, 5);
        OffsetRgn(moved, moves[i][0] * w, moves[i][1] * h);
        ok = CombineRgn(inner, inner, moved, 1); // RGN_AND
    }
    if (ok) ok = CombineRgn(inner, region, inner, 4) && SaveDC(dc); // RGN_DIFF
    if (ok) {
        ExtSelectClipRgn(dc, inner, 1);
        ok = FillRect(dc, &box, brush) != 0;
        RestoreDC(dc, -1);
    }
    DeleteObject(inner);
    DeleteObject(moved);
    return ok;
}
EXPORT int GetDCOrgEx(Handle dc, Point *out) {
    if (!out) return fail_with(87);
    *out = (Point){0, 0};
    Handle window = WindowFromDC(dc);
    return !window || ClientToScreen(window, out);
}
EXPORT int GetRandomRgn(Handle dc, Handle region, int which) {
    Rect box;
    Point at = {0, 0};
    if (which != 4) return 0; // no clip region is reported
    Handle window = WindowFromDC(dc);
    if (!window) return 0;
    if (!GetClientRect(window, &box) || !ClientToScreen(window, &at)) return -1;
    return SetRectRgn(region, at.x, at.y, at.x + box.right, at.y + box.bottom) ? 1 : -1;
}
// The mask selects per pixel between the results of two raster operations.
EXPORT int MaskBlt(Handle dst, int x, int y, int w, int h, Handle src, int sx, int sy, Handle mask, int mx, int my, u32 code) {
    enum { FRONT, BACK, MASK, SHEETS, COPY = 0x00cc0020 };
    u32 front = code & 0xffffff, back = code >> 8 & 0xff0000;
    if (!mask) return BitBlt(dst, x, y, w, h, src, sx, sy, front);
    if (w <= 0 || h <= 0 || w > 16384 || h > 16384) return fail_with(87);
    BitmapHeader header = {sizeof header, w, -h, 1, 32, 0, 0, {0}};
    Handle dc[SHEETS] = {0}, sheet[SHEETS] = {0}, old[SHEETS] = {0};
    u32 *pixels[SHEETS] = {0};
    int ok = 1;
    for (unsigned i = 0; i < SHEETS && ok; ++i) {
        dc[i] = CreateCompatibleDC(dst);
        sheet[i] = CreateDIBSection(dst, &header, 0, (void **)&pixels[i], 0, 0);
        ok = dc[i] && sheet[i] && pixels[i] && (old[i] = SelectObject(dc[i], sheet[i]));
    }
    if (ok) {
        Handle from = CreateCompatibleDC(dst), before = from ? SelectObject(from, mask) : 0;
        ok = before && BitBlt(dc[MASK], 0, 0, w, h, from, mx, my, COPY) &&
             BitBlt(dc[FRONT], 0, 0, w, h, dst, x, y, COPY) && BitBlt(dc[BACK], 0, 0, w, h, dst, x, y, COPY) &&
             BitBlt(dc[FRONT], 0, 0, w, h, src, sx, sy, front) && BitBlt(dc[BACK], 0, 0, w, h, src, sx, sy, back);
        if (before) SelectObject(from, before);
        if (from) DeleteDC(from);
    }
    if (ok) {
        for (size_t i = 0; i < (size_t)w * (size_t)h; ++i)
            if (!(pixels[MASK][i] & 0xffffff)) pixels[FRONT][i] = pixels[BACK][i];
        ok = BitBlt(dst, x, y, w, h, dc[FRONT], 0, 0, COPY);
    }
    for (unsigned i = 0; i < SHEETS; ++i) {
        if (old[i]) SelectObject(dc[i], old[i]);
        if (dc[i]) DeleteDC(dc[i]);
        if (sheet[i]) DeleteObject(sheet[i]);
    }
    return ok;
}
EXPORT int TranslateCharsetInfo(uintptr_t source, u32 *out, u32 flags) {
    static const struct { u16 charset, page, bit; } encodings[] = {
        {0, 1252, 0}, {238, 1250, 1}, {204, 1251, 2}, {161, 1253, 3}, {162, 1254, 4}, {177, 1255, 5},
        {178, 1256, 6}, {186, 1257, 7}, {163, 1258, 8}, {222, 874, 16}, {128, 932, 17}, {134, 936, 18},
        {129, 949, 19}, {136, 950, 20}, {130, 1361, 21}, {2, 42, 31}
    };
    if (!out || (flags != 1 && flags != 2 && flags != 4) || (flags == 4 && !source)) return fail_with(87);
    u32 value = flags == 4 ? *(const u32 *)source : (u32)source;
    for (unsigned i = 0; i < sizeof encodings / sizeof *encodings; ++i) {
        u32 bit = 1u << encodings[i].bit;
        if (flags == 4 ? !(value & bit) : value != (flags == 1 ? encodings[i].charset : encodings[i].page)) continue;
        for (unsigned k = 0; k < 8; ++k) out[k] = 0;
        out[0] = encodings[i].charset;
        out[1] = encodings[i].page;
        out[6] = bit;
        return 1;
    }
    return 0;
}
EXPORT int UnrealizeObject(Handle object) { return object != 0; } // no palette to realize
// GDI of PE32+ has no fonts of a single program yet.
EXPORT Handle AddFontMemResourceEx(const void *data, u32 size, void *reserved, u32 *count) {
    (void)data, (void)size, (void)reserved;
    if (count) *count = 0;
    return (Handle)fail_with(50);
}
EXPORT int RemoveFontMemResourceEx(Handle font) { return (void)font, fail_with(6); }

EXPORT int DrawStateW(Handle dc, Handle brush, void *callback, intptr_t data, uintptr_t extra, int x, int y, int w, int h, u32 flags) {
    enum { COMPLEX, TEXT, PREFIX, ICON, BITMAP, DISABLED = 0x20 };
    u32 kind = flags & 15;
    (void)brush;
    if (kind == TEXT || kind == PREFIX) {
        Rect box = {x, y, w ? x + w : x + 32767, h ? y + h : y + 32767};
        if (!data) return fail_with(87);
        int mode = SetBkMode(dc, 1);
        u32 color = flags & DISABLED ? SetTextColor(dc, GetSysColor(17)) : 0;
        int ok = DrawTextW(dc, (const u16 *)data, extra ? (int)extra : -1, &box, 0x20 | (kind == TEXT ? 0x800 : 0));
        if (flags & DISABLED) SetTextColor(dc, color);
        SetBkMode(dc, mode);
        return ok != 0;
    }
    if (kind == ICON) return DrawIconEx(dc, x, y, (Handle)data, w, h, 0, 0, 3);
    if (kind == COMPLEX && callback)
        return ((int (*)(Handle, intptr_t, uintptr_t, int, int))callback)(dc, data, extra, w, h);
    return fail_with(kind == BITMAP ? 50 : 87);
}
