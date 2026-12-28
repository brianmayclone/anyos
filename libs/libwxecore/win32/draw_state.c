// SPDX-License-Identifier: MIT
// DrawState: a text, an icon, a bitmap or what the program paints itself, as it
// looks when it is disabled, selected or of a single colour.
#ifdef _M_IX86
#include "runtime.h"
#define FAR_CALL __stdcall
void *malloc(size_t);
void free(void *);
typedef uintptr_t Handle;
typedef struct { int left, top, right, bottom; } Rect;
typedef struct { int x, y; } Point;
static int fail_with(u32 error) { return SetLastError(error), 0; }
u32 __stdcall GetSysColor(int);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
#else
#include "calls64.h"
#undef WIN
#define WIN(name, bytes) EXPORT
#define FAR_CALL
#endif
typedef struct { u32 size; int width, height; u16 planes, bits; u32 compression, bytes; int unused[4]; } Header;
typedef struct { int type, width, height, stride; u16 planes, bits; void *pixels; } BitmapInfo;
typedef struct { int icon; u32 x, y; Handle mask, color; } IconParts;
typedef int(FAR_CALL *Painter)(Handle, intptr_t, uintptr_t, int, int);
int FAR_CALL SaveDC(Handle);
int FAR_CALL RestoreDC(Handle, int);
int FAR_CALL SetViewportOrgEx(Handle, int, int, Point *);
Handle FAR_CALL CreateCompatibleDC(Handle);
Handle FAR_CALL CreateDIBSection(Handle, const void *, u32, void **, Handle, u32);
Handle FAR_CALL SelectObject(Handle, Handle);
Handle FAR_CALL GetCurrentObject(Handle, u32);
int FAR_CALL GetObjectW(Handle, int, void *);
int FAR_CALL DeleteObject(Handle);
int FAR_CALL DeleteDC(Handle);
int FAR_CALL BitBlt(Handle, int, int, int, int, Handle, int, int, u32);
int FAR_CALL FillRect(Handle, const Rect *, Handle);
int FAR_CALL DrawTextW(Handle, const u16 *, int, Rect *, u32);
int FAR_CALL DrawIconEx(Handle, int, int, Handle, int, int, u32, Handle, u32);
int FAR_CALL GetIconInfo(Handle, IconParts *);
u32 FAR_CALL SetTextColor(Handle, u32);
int FAR_CALL SetBkMode(Handle, int);

enum {
    KIND = 15, COMPLEX = 0, TEXT = 1, PREFIX = 2, ICON = 3, BITMAP = 4,
    UNION = 0x10, DISABLED = 0x20, MONO = 0x80, HIDE_PREFIX = 0x200, PREFIX_ONLY = 0x400, RIGHT = 0x8000,
    COPY = 0x00cc0020, LARGEST = 16384,
};
typedef struct {
    Painter painter;
    intptr_t data;
    uintptr_t extra;
    int w, h;
    u32 flags;
} Item;

static int is_text(const Item *it) { return (it->flags & KIND) == TEXT || (it->flags & KIND) == PREFIX; }
static u32 text_flags(const Item *it) {
    return 0x20 | ((it->flags & KIND) == TEXT ? 0x800 : 0) | (it->flags & RIGHT ? 2 : 0) | // DT_SINGLELINE, _NOPREFIX, _RIGHT
           (it->flags & HIDE_PREFIX ? 0x100000 : 0) | (it->flags & PREFIX_ONLY ? 0x200000 : 0);
}
static int text_length(const Item *it) { return it->extra ? (int)it->extra : -1; }

// The size of the item itself, where the caller gives none
static int measure(Handle dc, Item *it) {
    BitmapInfo bitmap = {0};
    IconParts parts = {0};
    if (it->w > 0 && it->h > 0) return 1;
    int w = 0, h = 0;
    if (is_text(it)) {
        Rect box = {0, 0, 0, 0};
        DrawTextW(dc, (const u16 *)it->data, text_length(it), &box, 0x400 | text_flags(it)); // DT_CALCRECT
        w = box.right, h = box.bottom;
    } else if ((it->flags & KIND) == BITMAP) {
        if (!GetObjectW((Handle)it->data, sizeof bitmap, &bitmap)) return 0;
        w = bitmap.width, h = bitmap.height;
    } else if ((it->flags & KIND) == ICON && GetIconInfo((Handle)it->data, &parts)) {
        if (GetObjectW(parts.color ? parts.color : parts.mask, sizeof bitmap, &bitmap))
            w = bitmap.width, h = parts.color ? bitmap.height : bitmap.height / 2;
        if (parts.color) DeleteObject(parts.color);
        if (parts.mask) DeleteObject(parts.mask);
    }
    if (it->w <= 0) it->w = w;
    if (it->h <= 0) it->h = h;
    return it->w > 0 && it->h > 0;
}
static int paint(Handle dc, const Item *it, int x, int y) {
    int ok = 0;
    if (is_text(it)) {
        Rect box = {x, y, x + it->w, y + it->h};
        int mode = SetBkMode(dc, 1);
        ok = DrawTextW(dc, (const u16 *)it->data, text_length(it), &box, text_flags(it)) != 0;
        SetBkMode(dc, mode);
    } else if ((it->flags & KIND) == ICON) {
        ok = DrawIconEx(dc, x, y, (Handle)it->data, it->w, it->h, 0, 0, 3); // DI_NORMAL
    } else if ((it->flags & KIND) == BITMAP) {
        Handle from = CreateCompatibleDC(dc), old = from ? SelectObject(from, (Handle)it->data) : 0;
        ok = old && BitBlt(dc, x, y, it->w, it->h, from, 0, 0, COPY);
        if (old) SelectObject(from, old);
        if (from) DeleteDC(from);
    } else if (SaveDC(dc)) {
        // The program paints at the origin.
        Point origin = {0, 0};
        SetViewportOrgEx(dc, 0, 0, &origin);
        SetViewportOrgEx(dc, origin.x + x, origin.y + y, 0);
        ok = it->painter(dc, it->data, it->extra, it->w, it->h);
        RestoreDC(dc, -1);
    }
    return ok;
}
static u32 pixel_of(u32 color) { return (color & 255) << 16 | (color & 0xff00) | (color >> 16 & 255); }
static int is_dark(u32 pixel) { return (pixel >> 16 & 255) * 77 + (pixel >> 8 & 255) * 150 + (pixel & 255) * 29 < 128 * 256; }

// The dark pixels of the item give the shape for one colour or a relief.
static int paint_shape(Handle dc, const Item *it, int x, int y, Handle brush) {
    enum { SHAPE, BELOW, INK, SHEETS };
    const int w = it->w + 1, h = it->h + 1;
    if (w > LARGEST || h > LARGEST) return fail_with(87);
    Header header = {sizeof header, w, -h, 1, 32, 0, 0, {0}};
    Handle sheet_dc[SHEETS] = {0}, sheet[SHEETS] = {0}, old[SHEETS] = {0};
    u32 *pixels[SHEETS] = {0};
    int ok = 1;
    for (unsigned i = 0; i < SHEETS && ok; ++i) {
        sheet_dc[i] = CreateCompatibleDC(dc);
        sheet[i] = CreateDIBSection(dc, &header, 0, (void **)&pixels[i], 0, 0);
        ok = sheet_dc[i] && sheet[i] && pixels[i] && (old[i] = SelectObject(sheet_dc[i], sheet[i]));
    }
    if (ok) {
        const size_t count = (size_t)w * (size_t)h;
        const Rect all = {0, 0, w, h};
        for (size_t i = 0; i < count; ++i) pixels[SHAPE][i] = 0xffffff;
        Handle font = SelectObject(sheet_dc[SHAPE], GetCurrentObject(dc, 6)); // OBJ_FONT
        ok = paint(sheet_dc[SHAPE], it, 0, 0) && BitBlt(sheet_dc[BELOW], 0, 0, w, h, dc, x, y, COPY);
        if (font) SelectObject(sheet_dc[SHAPE], font);
        const int mono = (it->flags & MONO) != 0;
        if (mono && brush) FillRect(sheet_dc[INK], &all, brush);
        const u32 light = pixel_of(GetSysColor(20)), shade = pixel_of(GetSysColor(16)); // 3DHILIGHT, 3DSHADOW
        for (size_t i = 0; ok && i < count; ++i) {
            const size_t column = i % (size_t)w;
            const int here = is_dark(pixels[SHAPE][i]);
            const int above = column && i >= (size_t)w && is_dark(pixels[SHAPE][i - (size_t)w - 1]);
            if (mono) {
                if (here) pixels[BELOW][i] = brush ? pixels[INK][i] : 0;
            } else if (here || above) {
                pixels[BELOW][i] = here ? shade : light;
            }
        }
        ok = ok && BitBlt(dc, x, y, w, h, sheet_dc[BELOW], 0, 0, COPY);
    }
    for (unsigned i = 0; i < SHEETS; ++i) {
        if (old[i]) SelectObject(sheet_dc[i], old[i]);
        if (sheet_dc[i]) DeleteDC(sheet_dc[i]);
        if (sheet[i]) DeleteObject(sheet[i]);
    }
    return ok;
}

int WIN(DrawStateW, 40) DrawStateW(Handle dc, Handle brush, void *painter, intptr_t data, uintptr_t extra, int x,
                                                  int y, int w, int h, u32 flags) {
    Item it = {(Painter)painter, data, extra, w, h, flags};
    const u32 kind = flags & KIND;
    if (kind > BITMAP || (kind == COMPLEX ? !painter : !data) || !measure(dc, &it)) return fail_with(87);
    if (!(flags & (DISABLED | MONO))) return paint(dc, &it, x, y);
    // Disabled text is grey, as in the menus and controls of anyOS.
    if (is_text(&it) && !(flags & MONO)) {
        const u32 color = SetTextColor(dc, GetSysColor(17)); // COLOR_GRAYTEXT
        const int ok = paint(dc, &it, x, y);
        SetTextColor(dc, color);
        return ok;
    }
    return paint_shape(dc, &it, x, y, brush);
}
int WIN(DrawStateA, 40) DrawStateA(Handle dc, Handle brush, void *painter, intptr_t data, uintptr_t extra, int x,
                                                  int y, int w, int h, u32 flags) {
    if ((flags & KIND) != TEXT && (flags & KIND) != PREFIX) return DrawStateW(dc, brush, painter, data, extra, x, y, w, h, flags);
    if (!data || extra > 65535) return fail_with(87);
    const int bytes = extra ? (int)extra : -1;
    const int units = MultiByteToWideChar(0, 0, (const char *)data, bytes, 0, 0);
    u16 *wide = units > 0 ? malloc((size_t)units * sizeof *wide) : 0;
    if (!wide) return fail_with(units > 0 ? 8 : 87);
    MultiByteToWideChar(0, 0, (const char *)data, bytes, wide, units);
    const int ok = DrawStateW(dc, brush, painter, (intptr_t)wide, extra ? (uintptr_t)units : 0, x, y, w, h, flags);
    free(wide);
    return ok;
}
