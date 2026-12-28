// SPDX-License-Identifier: MIT
// GDI+ text: measuring and drawing strings with the layout of DrawText.
#include "dispatcher.h"
#include "gdiplus_font.h"
#include "gdiplus_text.h"
#ifdef _M_ARM64
#include "gdiplus/graphics.h"
int GdipAddPathString(Path *, const u16 *, int, const FontFamily *, int, float, const RectF *, const StringFormat *);
int gp_private_text(Path *, const FontFamily *, const u16 *, int, float, const RectF *, const StringFormat *, RectF *, int *, int *);
#endif

typedef struct { int left, top, right, bottom; } Rect;
uintptr_t __stdcall CreateCompatibleDC(uintptr_t);
int __stdcall DeleteDC(uintptr_t);
uintptr_t __stdcall SelectObject(uintptr_t, uintptr_t);
int __stdcall DeleteObject(uintptr_t);
int __stdcall DrawTextW(uintptr_t, const u16 *, int, Rect *, u32);
int __stdcall SetBkMode(uintptr_t, int);
u32 __stdcall SetTextColor(uintptr_t, u32);
u32 __stdcall SetTextAlign(uintptr_t, u32);
int __stdcall GdipGetDC(Graphics *, uintptr_t *);
int __stdcall GdipReleaseDC(Graphics *, uintptr_t);
enum {
    DT_CENTER = 1, DT_RIGHT = 2, DT_WORDBREAK = 0x10, DT_NOCLIP = 0x100, DT_CALCRECT = 0x400, DT_NOPREFIX = 0x800,
    DT_EDITCONTROL = 0x2000, DT_PATH_ELLIPSIS = 0x4000, DT_END_ELLIPSIS = 0x8000, DT_RTLREADING = 0x20000,
    DT_WORD_ELLIPSIS = 0x40000, DT_HIDEPREFIX = 0x100000,
    HOTKEY_SHOW = 1, HOTKEY_HIDE = 2, NO_CLIP = 0x4000, UNLIMITED = 8192, // as far as GDI lays out text
    
    TRIM_ELLIPSIS_CHARACTER = 3, TRIM_ELLIPSIS_WORD, TRIM_ELLIPSIS_PATH
};

typedef struct {
    u32 flags;
    int margin; // GDI+ leaves a sixth of the em at both ends
    int width, height; // of the area, UNLIMITED without a limit
    int text_width, text_height;
} Layout;
static int length_of(const u16 *text, int n) {
    if (n >= 0) return n;
    for (n = 0; text[n]; ++n) {}
    return n;
}
static void extent(uintptr_t dc, const u16 *text, int n, const Layout *l, int *width, int *height) {
    Rect r = {0, 0, l->width, 0};
    int tall = n ? DrawTextW(dc, text, n, &r, (l->flags & ~(u32)(DT_CENTER | DT_RIGHT)) | DT_CALCRECT) : 0;
    *width = n ? r.right - r.left : 0;
    *height = n ? (r.bottom > r.top ? r.bottom - r.top : tall) : 0;
}
static Layout arrange(uintptr_t dc, const u16 *text, int n, const Font *font, const RectF *area, const StringFormat *f) {
    Layout l = {.margin = f->tight ? 0 : gdip_round(gdip_font_pixels(font, 96) / 6)};
    l.width = area->w > 0 && area->w < UNLIMITED ? gdip_round(area->w) - 2 * l.margin : UNLIMITED;
    l.height = area->h > 0 && area->h < UNLIMITED ? gdip_round(area->h) : UNLIMITED;
    if (l.width < 1) l.width = 1;
    l.flags = f->hotkey == HOTKEY_SHOW ? 0 : f->hotkey == HOTKEY_HIDE ? DT_HIDEPREFIX : DT_NOPREFIX;
    if (!(f->flags & NO_WRAP) && l.width != UNLIMITED) l.flags |= DT_WORDBREAK | DT_EDITCONTROL;
    if (f->flags & RIGHT_TO_LEFT) l.flags |= DT_RTLREADING;
    if (f->trimming == TRIM_ELLIPSIS_CHARACTER) l.flags |= DT_END_ELLIPSIS;
    if (f->trimming == TRIM_ELLIPSIS_WORD) l.flags |= DT_WORD_ELLIPSIS;
    if (f->trimming == TRIM_ELLIPSIS_PATH) l.flags |= DT_PATH_ELLIPSIS;
    const int align = f->flags & RIGHT_TO_LEFT ? FAR - f->align : f->align;
    l.flags |= align == CENTER ? DT_CENTER : align == FAR ? DT_RIGHT : 0;
    extent(dc, text, n, &l, &l.text_width, &l.text_height);
    return l;
}
// Where text of a size starts in an area that may have no limit.
static float place(float at, float size, float used, int align) {
    return align == CENTER ? at + (size - used) / 2 : align == FAR ? at + size - used : at;
}

int WIN(GdipMeasureString, 36)
GdipMeasureString(Graphics *g, const u16 *text, int n, const Font *font, const RectF *area, const StringFormat *format,
                  RectF *out, int *fitted, int *lines) {
    if (!g || !text || !font || !area || !out) return INVALID;
    const StringFormat *f = format ? format : &gdip_default_format;
    n = length_of(text, n);
#ifdef _M_ARM64
    if (font->family.face) {
        return gp_private_text(NULL, &font->family, text, n, gdip_font_pixels(font, 96), area, f, out, fitted, lines);
    }
#endif
    uintptr_t dc = CreateCompatibleDC(0), gdi = dc ? gdip_gdi_font(font, g) : 0;
    uintptr_t old = gdi ? SelectObject(dc, gdi) : 0;
    if (old) {
        Layout l = arrange(dc, text, n, font, area, f);
        int line, unused, count = n, width = l.text_width, height = l.text_height;
        extent(dc, L"x", 1, &l, &unused, &line);
        if (height > l.height) { // the longest start of the text that fits
            int low = 0, high = n;
            while (low < high) {
                const int middle = (low + high + 1) / 2;
                extent(dc, text, middle, &l, &width, &height);
                if (height > l.height) high = middle - 1;
                else low = middle;
            }
            extent(dc, text, count = low, &l, &width, &height);
        }
        float wide = n ? (float)(width + 2 * l.margin) : 0;
        if (area->w > 0 && wide > area->w) wide = area->w;
        const int align = f->flags & RIGHT_TO_LEFT ? FAR - f->align : f->align;
        *out = (RectF){place(area->x, area->w, wide, align), place(area->y, area->h, (float)height, f->line_align),
                       wide, (float)height};
        if (fitted) *fitted = count;
        if (lines) *lines = line > 0 ? (height + line / 2) / line : 0;
        SelectObject(dc, old);
    }
    if (gdi) DeleteObject(gdi);
    if (dc) DeleteDC(dc);
    return old ? OK : NO_MEMORY;
}

int WIN(GdipDrawString, 28)
GdipDrawString(Graphics *g, const u16 *text, int n, const Font *font, const RectF *area, const StringFormat *format,
               const Brush *brush) {
    if (!g || !text || !font || !area || !brush) return INVALID;
    if (g->borrowed) return BUSY;
    const StringFormat *f = format ? format : &gdip_default_format;
    n = length_of(text, n);
    if (!n || !(brush->argb >> 24) || g->private_target) return OK;
#ifdef _M_ARM64
    // DrawTextW on the borrowed DC ignores the Graphics world matrix.
    // Trace bitmap text on an identity surface, then transform the path
    // once at fill time. Private faces already provide vector outlines.
    if (font->family.face || !gp_is_identity(&g->state.world)) {
        Path path;
        gp_path_init(&path, FILL_WINDING);
        int result = GdipAddPathString(&path, text, n, &font->family, font->style,
                                       gdip_font_pixels(font, 96), area, f);
        if (!result && path.count) result = gp_fill_path(g, &path, brush);
        gp_path_free(&path);
        return result;
    }
#endif
    uintptr_t dc = 0, gdi = gdip_gdi_font(font, g);
    if (!gdi) return NO_MEMORY;
#ifdef _M_IX86
    dc = g->dc; // images have no DC here
    int status = dc ? OK : UNSUPPORTED;
#else
    int status = GdipGetDC(g, &dc);
#endif
    if (!status) {
        uintptr_t old = SelectObject(dc, gdi);
        const int mode = SetBkMode(dc, 1); // TRANSPARENT
        const u32 align = SetTextAlign(dc, 0), argb = brush->argb;
        const u32 color = SetTextColor(dc, (argb & 0xff00) | (argb >> 16 & 0xff) | (argb & 0xff) << 16);
        Layout l = arrange(dc, text, n, font, area, f);
        int left = gdip_round(area->x) + l.margin, width = l.width, height = l.text_height;
        const float tall = area->h > 0 ? area->h : 0;
        if (width == UNLIMITED) { // the point is the start, the middle or the end
            width = l.text_width;
            left -= l.flags & DT_CENTER ? width / 2 + l.margin : l.flags & DT_RIGHT ? width + 2 * l.margin : 0;
        }
        const int top = gdip_round(place(area->y, tall, (float)height, f->line_align));
        if (l.height < height && !(f->flags & NO_CLIP)) height = l.height;
        Rect r = {left, top, left + width, top + height};
        DrawTextW(dc, text, n, &r, l.flags | (f->flags & NO_CLIP || l.width == UNLIMITED ? DT_NOCLIP : 0));
        SetTextColor(dc, color);
        SetTextAlign(dc, align);
        SetBkMode(dc, mode);
        SelectObject(dc, old);
#ifndef _M_IX86
        status = GdipReleaseDC(g, dc);
#endif
    }
    DeleteObject(gdi);
    return status;
}
