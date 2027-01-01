// SPDX-License-Identifier: MIT
// SysHeader32: the titles above the columns of a list. The user changes the
// width of a column at its right edge and clicks a title to sort.
#include "list_toolbar_metrics.h"
#include "header_control.h"

enum { ITEM_LIMIT = 1024, EDGE = 5, LEAST = 0, ARROW = 12 };
enum { HDS_BUTTONS = 2, HDS_HIDDEN = 8 };
enum { HHT_NOWHERE = 1, HHT_ONHEADER = 2, HHT_ONDIVIDER = 4, HHT_ABOVE = 0x100, HHT_BELOW = 0x200, HHT_TORIGHT = 0x400,
       HHT_TOLEFT = 0x800 };
typedef struct {
    int width, format, image;
    uintptr_t data, bitmap;
    u16 *text;
} Title;
typedef struct {
    Title *items;
    int *order; // position on the screen to index
    int count, room, ansi, line, frozen;
    int pressed, inside, tracked, start_x, start_width; // one more than the index
    ControlScale scale;
    uintptr_t font, images;
} Header;
typedef struct { int x, y; u32 flags; int item; } HeaderHit; // HDHITTESTINFO
typedef struct { uintptr_t hwnd, after; int x, y, width, height; u32 flags; } Place; // WINDOWPOS

static Header *header_of(uintptr_t h) { return (Header *)GetWindowLongPtrW(h, 0); }
static void refresh(uintptr_t h, const Header *c) { if (!c->frozen) InvalidateRect(h, NULL, 0); }
static void measure(Header *c) {
    int height;
    text_width(control_font(c->scale, c->font), (const u16 *)L"Xg", &height);
    c->line = height > 0 ? height : control_px(c->scale, 16);
}
static int left_of(const Header *c, int item) {
    int x = 0;
    for (int i = 0; i < c->count && c->order[i] != item; ++i) x += c->items[c->order[i]].width;
    return x;
}
static int position_of(const Header *c, int item) {
    int i = 0;
    while (i < c->count && c->order[i] != item) ++i;
    return i;
}
static void move_to(Header *c, int item, int position) {
    int from = position_of(c, item);
    if (position < 0 || position >= c->count || from == c->count) return;
    for (; from < position; ++from) c->order[from] = c->order[from + 1];
    for (; from > position; --from) c->order[from] = c->order[from - 1];
    c->order[position] = item;
}
static int hit_test(uintptr_t h, const Header *c, HeaderHit *hit) {
    int r[4] = {0}, x = 0;
    GetClientRect(h, r);
    const int edge = control_px(c->scale, EDGE);
    hit->item = -1;
    hit->flags = (hit->y < 0 ? HHT_ABOVE : hit->y >= r[3] ? HHT_BELOW : 0) |
                 (hit->x < 0 ? HHT_TOLEFT : hit->x >= r[2] ? HHT_TORIGHT : 0);
    if (hit->flags) return -1;
    for (int i = 0; i < c->count; ++i) {
        int item = c->order[i], right = x + c->items[item].width;
        // The edge belongs to the column on its left.
        if (hit->x >= right - edge && hit->x < right + edge && (hit->x < right || i + 1 == c->count || c->items[c->order[i + 1]].width > edge)) {
            hit->flags = HHT_ONDIVIDER;
            return hit->item = item;
        }
        if (hit->x >= x && hit->x < right) {
            hit->flags = HHT_ONHEADER;
            return hit->item = item;
        }
        x = right;
    }
    hit->flags = HHT_NOWHERE;
    return -1;
}

static void draw_arrow(uintptr_t dc, int x, int middle, int up, u32 color) {
    for (int i = 0; i < 4; ++i) box(dc, x + 3 - i, middle + (up ? i - 2 : 1 - i), 2 * i + 1, 1, color);
}
static void draw(uintptr_t h, uintptr_t target, const Header *c) {
    Sheet s;
    if (!open_sheet(&s, h, target, control_font(c->scale, c->font))) return;
    const u32 face = GetSysColor(COLOR_FACE), line = GetSysColor(COLOR_LINE);
    box(s.dc, 0, 0, s.width, s.height, face);
    SetTextColor(s.dc, GetSysColor(COLOR_TEXT));
    for (int i = 0, x = 0; i < c->count && x < s.width; ++i) {
        const Title *t = &c->items[c->order[i]];
        const int right = x + t->width, middle = s.height / 2;
        if (right > 0 && t->width > 0) {
            if (c->pressed == c->order[i] + 1 && c->inside) box(s.dc, x, 0, t->width, s.height, GetSysColor(COLOR_WINDOW));
            int from = x + control_px(c->scale, TEXT_MARGIN + 2), to = right - control_px(c->scale, TEXT_MARGIN), wide, high;
            if (t->format & (HDF_SORTUP | HDF_SORTDOWN) && to - from > ARROW)
                draw_arrow(s.dc, to -= ARROW, middle, t->format & HDF_SORTUP, line);
            if (t->format & HDF_IMAGE && c->images && ImageList_GetIconSize(c->images, &wide, &high) && to - from >= wide) {
                int at = t->format & HDF_IMAGE_RIGHT ? to -= wide : from;
                ImageList_Draw(c->images, t->image, s.dc, at, middle - high / 2, 1);
                if (at == from) from += wide + 2;
            }
            int r[] = {from, 0, to, s.height};
            if (t->text && from < to)
                DrawTextW(s.dc, t->text, -1, r, DRAW_LINE | (t->format & HDF_ALIGN ? t->format & HDF_RIGHT ? 2 : 1 : 0));
            box(s.dc, right - 1, 3, 1, s.height - 6, line);
        }
        x = right;
    }
    box(s.dc, 0, s.height - 1, s.width, 1, line);
    close_sheet(&s);
}

static uintptr_t tell_item(uintptr_t h, const Header *c, int code, int item, int button, HeaderItem *change) {
    HeaderNotice n = {.item = item, .button = button, .change = change};
    return tell(h, c->ansi ? code : code - HDN_WIDE, &n);
}
static int assign(Title *t, const HeaderItem *from, int ansi) {
    if (from->mask & HDI_TEXT) {
        u16 *text = copy_text(from->text, ansi);
        if (!text) return 0;
        release(t->text);
        t->text = text;
    }
    if (from->mask & HDI_WIDTH) t->width = from->width < LEAST ? LEAST : from->width > 65535 ? 65535 : from->width;
    if (from->mask & HDI_FORMAT) t->format = from->format;
    if (from->mask & HDI_PARAM) t->data = from->data;
    if (from->mask & HDI_BITMAP) t->bitmap = from->bitmap;
    if (from->mask & HDI_IMAGE) t->image = from->image;
    return 1;
}
static uintptr_t insert(Header *c, uintptr_t where, const HeaderItem *from, int ansi) {
    const int at = where > (uintptr_t)c->count ? c->count : (int)where;
    if (!from || c->count >= ITEM_LIMIT) return UINTPTR_MAX;
    if (c->count == c->room) {
        const int room = c->room ? c->room * 2 : 16;
        Title *items = allocate(room * sizeof *items);
        int *order = allocate(room * sizeof *order);
        if (!items || !order) return release(items), release(order), UINTPTR_MAX;
        for (int i = 0; i < c->count; ++i) items[i] = c->items[i], order[i] = c->order[i];
        release(c->items), release(c->order);
        c->items = items, c->order = order, c->room = room;
    }
    Title t = {0};
    if (!c->count) c->ansi = ansi;
    if (!assign(&t, from, ansi)) return UINTPTR_MAX;
    for (int i = c->count; i > at; --i) c->items[i] = c->items[i - 1];
    for (int i = 0; i < c->count; ++i) if (c->order[i] >= at) ++c->order[i];
    c->items[at] = t;
    c->order[c->count++] = at;
    move_to(c, at, from->mask & HDI_ORDER ? from->order : at);
    return at;
}
static void remove_item(Header *c, int item) {
    move_to(c, item, c->count - 1);
    release(c->items[item].text);
    --c->count;
    for (int i = item; i < c->count; ++i) c->items[i] = c->items[i + 1];
    for (int i = 0; i < c->count; ++i) if (c->order[i] > item) --c->order[i];
    c->pressed = c->tracked = 0;
}
static uintptr_t change(uintptr_t h, Header *c, uintptr_t item, HeaderItem *to, int ansi) {
    if (item >= (uintptr_t)c->count || !to || tell_item(h, c, HDN_ITEMCHANGING, (int)item, 0, to)) return 0;
    if (!(c = header_of(h)) || item >= (uintptr_t)c->count || !assign(&c->items[item], to, ansi)) return 0;
    if (to->mask & HDI_ORDER) move_to(c, (int)item, to->order);
    refresh(h, c);
    tell_item(h, c, HDN_ITEMCHANGED, (int)item, 0, to);
    return 1;
}
static uintptr_t query(const Header *c, uintptr_t item, HeaderItem *out, int ansi) {
    if (item >= (uintptr_t)c->count || !out) return 0;
    const Title *t = &c->items[item];
    if (out->mask & HDI_WIDTH) out->width = t->width;
    if (out->mask & HDI_FORMAT) out->format = t->format;
    if (out->mask & HDI_PARAM) out->data = t->data;
    if (out->mask & HDI_BITMAP) out->bitmap = t->bitmap;
    if (out->mask & HDI_IMAGE) out->image = t->image;
    if (out->mask & HDI_ORDER) out->order = position_of(c, (int)item);
    if (out->mask & HDI_TEXT) give_text(t->text, out->text, out->capacity, ansi);
    return 1;
}
static uintptr_t set_order(Header *c, uintptr_t count, const int *order) {
    if (count != (uintptr_t)c->count || !order) return 0;
    for (int i = 0; i < c->count; ++i) {
        if (order[i] < 0 || order[i] >= c->count) return 0;
        for (int j = 0; j < i; ++j) if (order[i] == order[j]) return 0;
    }
    for (int i = 0; i < c->count; ++i) c->order[i] = order[i];
    return 1;
}

static uintptr_t message(uintptr_t h, Header *c, u32 m, uintptr_t w, uintptr_t l) {
    uintptr_t result = 1;
    switch (m) {
    case HDM_GETITEMCOUNT: return c->count;
    case HDM_GETIMAGELIST: return c->images;
    case 0x1203: case HDM_GETITEMW: return query(c, w, (HeaderItem *)l, m != HDM_GETITEMW);
    case 0x1204: case HDM_SETITEMW: return change(h, c, w, (HeaderItem *)l, m != HDM_SETITEMW);
    case HDM_HITTEST: return l ? (uintptr_t)(intptr_t)hit_test(h, c, (HeaderHit *)l) : UINTPTR_MAX;
    case HDM_ORDERTOINDEX: return w < (uintptr_t)c->count ? (uintptr_t)c->order[w] : w;
    case HDM_GETITEMRECT: {
        int *r = (int *)l, client[4] = {0};
        if (!r || w >= (uintptr_t)c->count) return 0;
        GetClientRect(h, client);
        r[0] = left_of(c, (int)w), r[1] = 0, r[2] = r[0] + c->items[w].width, r[3] = client[3];
        return 1;
    }
    case HDM_GETORDERARRAY:
        if (!l || w < (uintptr_t)c->count) return 0;
        for (int i = 0; i < c->count; ++i) ((int *)l)[i] = c->order[i];
        return 1;
    case HDM_LAYOUT: { // the place at the top of the rectangle, which loses it
        struct { int *rect; Place *place; } *layout = (void *)l;
        if (!layout || !layout->rect || !layout->place) return 0;
        int *r = layout->rect, height = style_of(h) & HDS_HIDDEN ? 0 : header_height(c->scale, c->line);
        *layout->place = (Place){h, 0, r[0], r[1], r[2] - r[0], height, 0x10 | 4};
        r[1] += height;
        return 1;
    }
    case 0x1201: case HDM_INSERTITEMW: result = insert(c, w, (const HeaderItem *)l, m != HDM_INSERTITEMW); break;
    case HDM_DELETEITEM:
        if (w >= (uintptr_t)c->count) return 0;
        remove_item(c, (int)w);
        break;
    case HDM_SETIMAGELIST: result = c->images, c->images = l; break;
    case HDM_SETORDERARRAY: result = set_order(c, w, (const int *)l); break;
    case 0x2005: result = !c->ansi, c->ansi = !w; return result;
    case 0x2006: return !c->ansi;
    default: return 0;
    }
    refresh(h, c);
    return result;
}

static void pointer(uintptr_t h, Header *c, u32 m, uintptr_t l) {
    HeaderHit hit = {.x = (int16_t)l, .y = (int16_t)(l >> 16)};
    if (m == 0x200 && c->tracked) {
        const int item = c->tracked - 1, width = c->start_width + hit.x - c->start_x;
        HeaderItem to = {.mask = HDI_WIDTH, .width = width < LEAST ? LEAST : width};
        if (to.width == c->items[item].width || tell_item(h, c, HDN_TRACK, item, 0, &to)) return;
        change(h, c, item, &to, 0);
        return;
    }
    const int item = hit_test(h, c, &hit);
    if (m == 0x200) {
        const int inside = item >= 0 && item + 1 == c->pressed;
        if (c->pressed && inside != c->inside) c->inside = inside, refresh(h, c);
        return;
    }
    if (m == 0x202) {
        const int tracked = c->tracked, clicked = c->pressed && item + 1 == c->pressed;
        c->tracked = c->pressed = 0;
        if (GetCapture() == h) ReleaseCapture();
        refresh(h, c);
        HeaderItem now = {.mask = HDI_WIDTH, .width = tracked ? c->items[tracked - 1].width : 0};
        if (tracked) tell_item(h, c, HDN_ENDTRACK, tracked - 1, 0, &now);
        else if (clicked) tell_item(h, c, HDN_ITEMCLICK, item, 0, NULL);
        return;
    }
    if (item < 0) return;
    if (hit.flags == HHT_ONDIVIDER) {
        HeaderItem now = {.mask = HDI_WIDTH, .width = c->items[item].width};
        if (m == 0x203) {
            tell_item(h, c, HDN_DIVIDERDBLCLICK, item, 0, NULL);
            return;
        }
        if (tell_item(h, c, HDN_BEGINTRACK, item, 0, &now) || !(c = header_of(h)) || item >= c->count) return;
        c->tracked = item + 1, c->start_x = hit.x, c->start_width = c->items[item].width;
    } else {
        if (!(style_of(h) & HDS_BUTTONS)) return;
        if (m == 0x203 && (tell_item(h, c, HDN_ITEMDBLCLICK, item, 0, NULL), !(c = header_of(h)))) return;
        c->pressed = item + 1, c->inside = 1;
        refresh(h, c);
    }
    SetCapture(h);
}

uintptr_t __stdcall wxe_header_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    Header *c = header_of(h);
    if (m == 1) {
        if (!c && !(c = allocate(sizeof *c))) return UINTPTR_MAX;
        c->scale = control_scale(h);
        measure(c);
        SetWindowLongPtrW(h, 0, (uintptr_t)c);
        return 0;
    }
    if (!c) return DefWindowProcW(h, m, w, l);
    if ((m >= 0x1200 && m < 0x1220) || m == 0x2005 || m == 0x2006) return message(h, c, m, w, l);
    switch (m) {
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        if (c->scale.own_font) DeleteObject(c->scale.own_font);
        while (c->count) remove_item(c, c->count - 1);
        release(c->items), release(c->order), release(c);
        return 0;
    case 5: case 0x0a: refresh(h, c); return 0;
    case 0x0b: c->frozen = !w; refresh(h, c); return 0;
    case 0x0f: case 0x318: {
        uintptr_t paint[32], dc = w ? w : BeginPaint(h, paint);
        if (dc) draw(h, dc, c);
        if (dc && !w) EndPaint(h, paint);
        return 0;
    }
    case 0x14: return 1;
    case 0x30: c->font = w; measure(c); refresh(h, c); return 0;
    case 0x31: return control_font(c->scale, c->font);
    case 0x200: case 0x201: case 0x202: case 0x203: pointer(h, c, m, l); return 0;
    case 0x215: c->tracked = c->pressed = 0; refresh(h, c); return 0; // WM_CAPTURECHANGED
    }
    return DefWindowProcW(h, m, w, l);
}
