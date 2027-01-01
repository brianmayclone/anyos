// SPDX-License-Identifier: MIT
// msctls_statusbar32: a line at the lower edge of a window with up to 256
// parts, each with a text, an icon or a drawing of the program.
#include "bar_place.h"
#include "status_bar.h"
int __stdcall DrawIconEx(uintptr_t, int, int, uintptr_t, int, int, u32, uintptr_t, u32);
int __stdcall SaveDC(uintptr_t);
int __stdcall RestoreDC(uintptr_t, int);
int __stdcall IntersectClipRect(uintptr_t, int, int, int, int);
uintptr_t __stdcall CreateFontW(int, int, int, int, int, u32, u32, u32, u32, u32, u32, u32, u32, const u16 *);
u32 __stdcall GetDpiForWindow(uintptr_t);

enum { MOST_PARTS = 256, SIMPLE_PART = 255, OWNER_DRAWN = 0x1000, NO_BORDERS = 0x100, ICON_SIZE = 16 };
enum { PART_GAP = 2, BAR_TOP = 2, SBN_SIMPLEMODECHANGE = -880 };
typedef struct {
    int right; // -1 reaches the end of the window
    u32 type;
    u16 *text, *tip;
    uintptr_t data, icon;
} Part;
typedef struct {
    Part *parts, simple;
    int count, minimum, line, is_simple, ansi, placing;
    uintptr_t font, own_font; // given by the program, and what the bar takes without one
    u32 back; // CLR_DEFAULT is the color of the desktop
} StatusBar;
typedef struct {
    u32 type, id, item, action, state;
    uintptr_t hwnd, dc;
    int rect[4];
    uintptr_t data;
} DrawItem; // DRAWITEMSTRUCT
typedef struct { NoticeHeader header; uintptr_t item, data; int x, y; intptr_t hit; } MouseNotice; // NMMOUSE

// The font of messages of the system in the size of the window, not the small
// one that other controls start with.
static uintptr_t message_font(uintptr_t h) {
    const int dpi = (int)GetDpiForWindow(h);
    return CreateFontW(-(12 * (dpi < 96 ? 96 : dpi) + 48) / 96, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, L"Segoe UI");
}
static uintptr_t bar_font(const StatusBar *s) { return s->font ? s->font : s->own_font; }
static void measure(StatusBar *s) {
    text_width(bar_font(s), L"Ag", &s->line);
    if (s->line <= 0) s->line = 16;
}
static int bar_height(const StatusBar *s) {
    return (s->line > s->minimum ? s->line : s->minimum) + 2 * BAR_TOP + 2;
}
static Part *part_of(StatusBar *s, u32 index) {
    if (index == SIMPLE_PART) return &s->simple;
    return index < (u32)s->count ? &s->parts[index] : NULL;
}
static int part_rect(uintptr_t h, const StatusBar *s, int index, int *r) {
    int client[4] = {0};
    if (index < 0 || index >= s->count) return 0;
    GetClientRect(h, client);
    r[0] = index ? s->parts[index - 1].right + PART_GAP : 0;
    r[1] = BAR_TOP;
    r[2] = s->parts[index].right == -1 ? client[2] : s->parts[index].right;
    r[3] = client[3];
    if (r[2] < r[0]) r[2] = r[0];
    return 1;
}
static void forget_parts(StatusBar *s, int from) {
    for (int i = from; i < s->count; ++i) release(s->parts[i].text), release(s->parts[i].tip);
}
static int set_parts(uintptr_t h, StatusBar *s, int count, const int *edges) {
    if (count < 1 || count > MOST_PARTS || !edges) return 0;
    Part *parts = allocate(count * sizeof *parts);
    if (!parts) return 0;
    forget_parts(s, count);
    for (int i = 0; i < count; ++i) {
        if (i < s->count) parts[i] = s->parts[i];
        parts[i].right = edges[i];
    }
    release(s->parts);
    s->parts = parts, s->count = count;
    InvalidateRect(h, NULL, 0);
    return 1;
}
static int set_text(uintptr_t h, StatusBar *s, u32 index, const void *text, int ansi) {
    Part *p = part_of(s, index & 255);
    if (!p) return 0;
    const u32 type = index & 0xff00;
    u16 *copy = NULL;
    if (type & OWNER_DRAWN) p->data = (uintptr_t)text;
    else if (!(copy = copy_text(text, ansi))) return 0;
    release(p->text);
    p->text = copy, p->type = type;
    InvalidateRect(h, NULL, 0);
    return 1;
}
static uintptr_t text_length(const Part *p) {
    uintptr_t n = 0;
    while (p && p->text && p->text[n]) ++n;
    return n | (p ? p->type << 16 : 0);
}

static void draw_text(uintptr_t dc, const u16 *text, int left, int top, int right, int bottom) {
    // One tab centres what follows, a second one moves it to the right.
    static const u32 align[] = {0, 1, 2};
    while (text && *text) {
        int n = 0, r[] = {left + TEXT_MARGIN, top, right - TEXT_MARGIN, bottom}, tabs = 0;
        while (*text == '\t' && tabs < 2) ++text, ++tabs;
        while (text[n] && text[n] != '\t') ++n;
        if (n) DrawTextW(dc, text, n, r, DRAW_LINE | align[tabs]);
        text += n;
        if (*text != '\t') break;
        // The next text counts its tabs from the left as well.
        if (tabs && text[1] != '\t') {
            int rest = 0, right_text[] = {left + TEXT_MARGIN, top, right - TEXT_MARGIN, bottom};
            ++text;
            while (text[rest] && text[rest] != '\t') ++rest;
            DrawTextW(dc, text, rest, right_text, DRAW_LINE | 2);
            break;
        }
    }
}
static void draw_part(uintptr_t h, const StatusBar *s, uintptr_t dc, const Part *p, int index, const int *r) {
    if (r[2] <= r[0]) return;
    if (p->type & OWNER_DRAWN) {
        DrawItem item = {.id = (u32)GetWindowLongPtrW(h, -12), .item = (u32)index, .hwnd = h, .dc = dc,
                         .rect = {r[0], r[1], r[2], r[3]}, .data = p->data};
        const int saved = SaveDC(dc);
        IntersectClipRect(dc, r[0], r[1], r[2], r[3]);
        SendMessageW(GetParent(h), 0x2b, item.id, (uintptr_t)&item); // WM_DRAWITEM
        RestoreDC(dc, saved);
        return;
    }
    int left = r[0];
    if (p->icon) {
        DrawIconEx(dc, left + TEXT_MARGIN, (r[1] + r[3] - ICON_SIZE) / 2, p->icon, ICON_SIZE, ICON_SIZE, 0, 0, 3);
        left += ICON_SIZE + TEXT_MARGIN;
    }
    SetTextColor(dc, GetSysColor(COLOR_TEXT));
    draw_text(dc, p->text, left, r[1], r[2], r[3]);
    if (index + 1 < s->count && !(p->type & NO_BORDERS)) box(dc, r[2], r[1] + 3, 1, r[3] - r[1] - 6, GetSysColor(COLOR_LINE));
}
static void paint(uintptr_t h, const StatusBar *s, uintptr_t target) {
    Sheet sheet;
    if (!open_sheet(&sheet, h, target, bar_font(s))) return;
    box(sheet.dc, 0, 0, sheet.width, sheet.height, s->back == 0xff000000u ? GetSysColor(COLOR_FACE) : s->back);
    SetBkMode(sheet.dc, 1);
    if (s->is_simple) {
        const int r[] = {0, BAR_TOP, sheet.width, sheet.height};
        draw_part(h, s, sheet.dc, &s->simple, SIMPLE_PART, r);
    } else {
        for (int i = 0; i < s->count; ++i) {
            int r[4];
            if (part_rect(h, s, i, r)) draw_part(h, s, sheet.dc, &s->parts[i], i, r);
        }
    }
    close_sheet(&sheet);
}
static void place(uintptr_t h, StatusBar *s) {
    if (s->placing) return;
    s->placing = 1;
    place_bar(h, 1, bar_height(s));
    s->placing = 0;
    InvalidateRect(h, NULL, 0);
}
static uintptr_t tell_mouse(uintptr_t h, StatusBar *s, int code, uintptr_t l) {
    MouseNotice n = {.item = UINTPTR_MAX - 1, .x = (int16_t)l, .y = (int16_t)(l >> 16)};
    for (int i = 0, r[4]; !s->is_simple && i < s->count; ++i)
        if (part_rect(h, s, i, r) && n.x >= r[0] && n.x < r[2]) n.item = (uintptr_t)i;
    if (s->is_simple) n.item = SIMPLE_PART;
    return tell(h, code, &n);
}

uintptr_t __stdcall wxe_status_bar_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    StatusBar *s = (StatusBar *)GetWindowLongPtrW(h, 0);
    if (m == 1) { // WM_CREATE: the title is the text of the first part
        const struct { void *data; uintptr_t module, menu, parent; int size[4]; u32 style; const u16 *name; } *made = (const void *)l;
        s = allocate(sizeof *s);
        if (!s) return UINTPTR_MAX;
        *s = (StatusBar){.back = 0xff000000u, .own_font = message_font(h)};
        s->parts = allocate(sizeof *s->parts);
        if (!s->parts) return DeleteObject(s->own_font), release(s), UINTPTR_MAX;
        s->count = 1, s->parts->right = -1;
        SetWindowLongPtrW(h, 0, (uintptr_t)s);
        if (made && made->name) set_text(h, s, 0, made->name, 0);
        measure(s);
        place(h, s);
        return 0;
    }
    if (!s) return DefWindowProcW(h, m, w, l);
    Part *p;
    switch (m) {
    case 0x82: // WM_NCDESTROY
        SetWindowLongPtrW(h, 0, 0);
        forget_parts(s, 0);
        DeleteObject(s->own_font);
        release(s->simple.text), release(s->simple.tip), release(s->parts), release(s);
        return 0;
    case 5: place(h, s); return 0;
    case 0x0f: {
        uint8_t ps[80];
        const uintptr_t dc = w ? w : BeginPaint(h, ps);
        if (dc) paint(h, s, dc);
        if (!w) EndPaint(h, ps);
        return 0;
    }
    case 0x318: paint(h, s, w); return 0; // WM_PRINTCLIENT
    case 0x14: return 1;
    case 0x30: s->font = w; measure(s); place(h, s); return 0;
    case 0x31: return bar_font(s);
    case 0x0c: return set_text(h, s, 0, (const void *)l, 0);
    case 0x0d: return give_text(s->parts->text, (void *)l, (int)w, 0);
    case 0x0e: return text_length(s->parts) & 0xffff;
    case 0x202: tell_mouse(h, s, NM_CLICK, l); return 0;
    case 0x203: tell_mouse(h, s, NM_DBLCLK, l); return 0;
    case 0x205: return tell_mouse(h, s, NM_RCLICK, l) ? 0 : DefWindowProcW(h, m, w, l);
    case 0x401: case 0x40b: return set_text(h, s, (u32)w, (const void *)l, m == 0x401); // SB_SETTEXT
    case 0x402: case 0x40d: // SB_GETTEXT
        p = part_of(s, (u32)w & 255);
        if (!p) return 0;
        if (p->type & OWNER_DRAWN) return p->data;
        // The caller has made room for the length that SB_GETTEXTLENGTH says.
        if (l) give_text(p->text, (void *)l, TEXT_LIMIT, m == 0x402);
        return text_length(p);
    case 0x403: case 0x40c: return text_length(part_of(s, (u32)w & 255));
    case 0x404: return set_parts(h, s, (int)w, (const int *)l);
    case 0x406:
        for (int i = 0; l && i < (int)w && i < s->count; ++i) ((int *)l)[i] = s->parts[i].right;
        return s->count;
    case 0x407: // SB_GETBORDERS: at the sides, above and between the parts
        if (!l) return 0;
        ((int *)l)[0] = 0, ((int *)l)[1] = BAR_TOP, ((int *)l)[2] = PART_GAP;
        return 1;
    case 0x408: s->minimum = (int)w; return 0; // takes effect with WM_SIZE
    case 0x409:
        if (s->is_simple != (w != 0)) {
            s->is_simple = w != 0;
            tell_plain(h, SBN_SIMPLEMODECHANGE);
            InvalidateRect(h, NULL, 0);
        }
        return 1;
    case 0x40a: return l && part_rect(h, s, (int)w, (int *)l);
    case 0x40e: return s->is_simple;
    case 0x40f: // SB_SETICON
        p = part_of(s, w == UINTPTR_MAX || (int)w == -1 ? SIMPLE_PART : (u32)w);
        if (!p) return 0;
        p->icon = l;
        InvalidateRect(h, NULL, 0);
        return 1;
    case 0x414: p = part_of(s, (int)w == -1 ? SIMPLE_PART : (u32)w); return p ? p->icon : 0;
    case 0x410: case 0x411: // SB_SETTIPTEXT
        p = part_of(s, (u32)w);
        if (p) release(p->tip), p->tip = copy_text((const void *)l, m == 0x410);
        return 0;
    case 0x412: case 0x413: // SB_GETTIPTEXT
        p = part_of(s, w & 0xffff);
        return p && l ? (uintptr_t)give_text(p->tip, (void *)l, (int)(w >> 16 & 0xffff), m == 0x412) : 0;
    case 0x2001: { // SB_SETBKCOLOR
        const u32 before = s->back;
        s->back = (u32)l;
        InvalidateRect(h, NULL, 0);
        return before;
    }
    case 0x2005: { const int before = !s->ansi; s->ansi = !w; return before; }
    case 0x2006: return !s->ansi;
    }
    return DefWindowProcW(h, m, w, l);
}

uintptr_t WIN(CreateStatusWindowW, 16) CreateStatusWindowW(int style, const u16 *text, uintptr_t parent, u32 id) {
    return CreateWindowExW(0, L"msctls_statusbar32", text, (u32)style, 0, 0, 0, 0, parent, id, 0, NULL);
}
uintptr_t WIN(CreateStatusWindowA, 16) CreateStatusWindowA(int style, const char *text, uintptr_t parent, u32 id) {
    u16 *wide = copy_text(text, 1);
    const uintptr_t h = CreateStatusWindowW(style, wide, parent, id);
    release(wide);
    return h;
}
