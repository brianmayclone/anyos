// SPDX-License-Identifier: MIT
// STATIC as a window of its own: splash pictures, receivers of messages whose
// procedure the program replaces, and boxes for other windows. The desktop
// draws the others, see own_static_box.
#include "control_kit.h"
#include "static_box.h"
int __stdcall DrawIconEx(uintptr_t, int, int, uintptr_t, int, int, u32, uintptr_t, u32);
int __stdcall GetObjectW(uintptr_t, int, void *);
int __stdcall GetWindowTextW(uintptr_t, u16 *, int);

enum { SS_TYPE = 31, SS_ICON = 3, SS_SIMPLE = 11, SS_NOWRAP = 12, SS_BITMAP = 14, SS_NOPREFIX = 0x80, SS_CENTERIMAGE = 0x200,
       SS_REALSIZE = 0x800 };
typedef struct { uintptr_t image, font; } StaticBox;
typedef struct {
    int type, width, height, stride;
    unsigned short planes, depth;
    void *bits;
} Bitmap;

static int image_size(uintptr_t image, Bitmap *b) { return GetObjectW(image, sizeof *b, b) && b->width > 0 && b->height > 0; }

static void paint_picture(const Sheet *s, uintptr_t image, u32 style) {
    if ((style & SS_TYPE) == SS_ICON) {
        const int at = style & SS_CENTERIMAGE;
        DrawIconEx(s->dc, at ? (s->width - 32) / 2 : 0, at ? (s->height - 32) / 2 : 0, image, 0, 0, 0, 0, 3 | 8);
        return;
    }
    Bitmap b;
    uintptr_t dc = image_size(image, &b) ? CreateCompatibleDC(s->dc) : 0;
    if (!dc) return;
    const uintptr_t before = SelectObject(dc, image);
    const int x = style & SS_CENTERIMAGE ? (s->width - b.width) / 2 : 0, y = style & SS_CENTERIMAGE ? (s->height - b.height) / 2 : 0;
    BitBlt(s->dc, x, y, b.width, b.height, dc, 0, 0, 0xcc0020);
    SelectObject(dc, before);
    DeleteDC(dc);
}
static void paint_text(uintptr_t h, const Sheet *s, u32 style) {
    u16 text[TEXT_LIMIT];
    const u32 type = style & SS_TYPE;
    if (type > 2 && type != SS_SIMPLE && type != SS_NOWRAP) return;
    if (!GetWindowTextW(h, text, TEXT_LIMIT)) return;
    u32 format = type <= 2 ? type | 0x10 : 0; // DT_CENTER and DT_RIGHT have the values of the styles; DT_WORDBREAK
    if (type == SS_SIMPLE || style & SS_CENTERIMAGE) format = (format & 3) | 0x20 | 4;
    if (style & SS_NOPREFIX) format |= 0x800;
    int r[] = {0, 0, s->width, s->height};
    SetTextColor(s->dc, GetSysColor(COLOR_TEXT));
    DrawTextW(s->dc, text, -1, r, format | 0x40);
}
static void paint(uintptr_t h, const StaticBox *b, uintptr_t given) {
    uint64_t record[16];
    const uintptr_t target = given ? given : BeginPaint(h, record);
    const u32 style = style_of(h), type = style & SS_TYPE;
    Sheet s;
    if (target && open_sheet(&s, h, target, b ? b->font : 0)) {
        box(s.dc, 0, 0, s.width, s.height, GetSysColor(COLOR_FACE));
        if (b && b->image && (type == SS_ICON || type == SS_BITMAP)) paint_picture(&s, b->image, style);
        else paint_text(h, &s, style);
        close_sheet(&s);
    }
    if (!given) EndPaint(h, record);
}
static uintptr_t set_image(uintptr_t h, StaticBox *b, uintptr_t image) {
    const uintptr_t before = b->image;
    const u32 style = style_of(h);
    Bitmap size;
    b->image = image;
    // The window takes the size of its picture unless it is told not to.
    if (image && (style & SS_TYPE) == SS_BITMAP && !(style & (SS_CENTERIMAGE | SS_REALSIZE)) && image_size(image, &size))
        SetWindowPos(h, 0, 0, 0, size.width, size.height, 2 | 4 | 0x10);
    InvalidateRect(h, NULL, 0);
    return before;
}

uintptr_t __stdcall wxe_static_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    StaticBox *b = (StaticBox *)GetWindowLongPtrW(h, 0);
    switch (m) {
    case 1:
        b = allocate(sizeof *b);
        SetWindowLongPtrW(h, 0, (uintptr_t)b);
        return b ? 0 : (uintptr_t)-1;
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        release(b);
        break;
    case 15: paint(h, b, w); return 0;
    case 0x14: return 1; // the whole area is painted at once
    case 0x84: return style_of(h) & 0x100 ? 1 : UINTPTR_MAX; // SS_NOTIFY takes clicks, others let them through
    case 0x30:
        if (b) b->font = w;
        if (l & 0xffff) InvalidateRect(h, NULL, 0);
        return 0;
    case 0x31: return b ? b->font : 0;
    case 0xc: {
        const uintptr_t result = DefWindowProcW(h, m, w, l);
        InvalidateRect(h, NULL, 0);
        return result;
    }
    case 0x170: return b ? set_image(h, b, w) : 0; // STM_SETICON
    case 0x172: return b ? set_image(h, b, l) : 0; // STM_SETIMAGE
    case 0x171: case 0x173: return b ? b->image : 0;
    }
    return DefWindowProcW(h, m, w, l);
}
