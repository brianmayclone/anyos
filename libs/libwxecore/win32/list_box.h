// SPDX-License-Identifier: MIT
// The LISTBOX class: strings or item data, single and multiple selection,
// keyboard, scrolling and items drawn by the parent. It is an ordinary window
// procedure in the process, so programs can derive classes from it.
#pragma once
typedef struct {
    u16 *text;
    uintptr_t data;
    int height, selected;
} ListItem;
typedef struct {
    ListItem *items;
    int count, room, top, caret, anchor, line, frozen, extent;
    u32 font;
} ListBox;
enum { LBS_NOTIFY = 1, LBS_SORT = 2, LBS_MULTIPLE = 8, LBS_FIXED = 16, LBS_VARIABLE = 32, LBS_STRINGS = 64,
       LBS_EXTENDED = 0x800, LBS_NOSEL = 0x4000 };
enum { LIST_ERR = -1, LIST_NOROOM = -2, LIST_BAR = 8, LIST_ITEMS = 1 << 20, ODA_ALL = 1, ODS_SELECTED = 1, ODS_DISABLED = 4,
       ODS_FOCUS = 16 };

static uintptr_t list_parent(uintptr_t h) { return GetWindowLongPtrW(h, -8); }
static u32 list_style(uintptr_t h) { return (u32)GetWindowLongPtrW(h, -16); }
static int list_drawn(u32 style) { return style & (LBS_FIXED | LBS_VARIABLE); }
static int list_strings(u32 style) { return !list_drawn(style) || style & LBS_STRINGS; }
static int list_many(u32 style) { return style & (LBS_MULTIPLE | LBS_EXTENDED); }
static void list_notify(uintptr_t h, u32 code) {
    u32 id = GetWindowLongPtrW(h, -12) & 0xffff;
    if (list_style(h) & LBS_NOTIFY) SendMessageW(list_parent(h), 0x111, id | code << 16, h);
}
static u32 list_fold(u32 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
// Negative, zero or positive; a prefix matches when "whole" is not set.
static int list_compare(const u16 *a, const u16 *b, int whole) {
    for (;; ++a, ++b) {
        if (!*a) return whole && *b ? -1 : 0;
        int d = (int)list_fold(*a) - (int)list_fold(*b);
        if (d) return d;
    }
}
static int list_height(const ListBox *c, u32 style, int i) {
    return style & LBS_VARIABLE && i < c->count ? c->items[i].height : c->line;
}
static int list_client(uintptr_t h, int *width) {
    int r[4] = {0};
    GetClientRect(h, r);
    if (width) *width = r[2];
    return r[3];
}
// The largest first item that still fills the window.
static int list_last_top(const ListBox *c, u32 style, int height) {
    int i = c->count;
    while (i > 0 && (height -= list_height(c, style, i - 1)) >= 0) --i;
    return i < c->count ? i : c->count ? c->count - 1 : 0;
}
static void list_scroll(uintptr_t h, ListBox *c, int top) {
    int last = list_last_top(c, list_style(h), list_client(h, NULL));
    if (top > last) top = last;
    c->top = top < 0 ? 0 : top;
}
static void list_show(uintptr_t h, ListBox *c, int i) {
    if (i < 0) return;
    if (i < c->top) c->top = i;
    u32 style = list_style(h);
    int room = list_client(h, NULL);
    for (int k = i; k >= c->top; --k)
        if ((room -= list_height(c, style, k)) < 0) {
            c->top = k < i ? k + 1 : i;
            break;
        }
}
static int list_rect(uintptr_t h, const ListBox *c, int i, int *r) {
    u32 style = list_style(h);
    int width, height = list_client(h, &width), y = 0;
    if (list_last_top(c, style, height) > 0) width -= LIST_BAR;
    for (int k = c->top; k < i; ++k) y += list_height(c, style, k);
    for (int k = i; k < c->top; ++k) y -= list_height(c, style, k);
    r[0] = 0, r[1] = y, r[2] = width, r[3] = y + list_height(c, style, i);
    return i >= c->top && y < height;
}
static int list_hit(uintptr_t h, const ListBox *c, int y, int *outside) {
    u32 style = list_style(h);
    int i = c->top, height = list_client(h, NULL);
    *outside = y < 0 || y >= height;
    if (y < 0) return c->top ? c->top - 1 : 0;
    for (; i < c->count; ++i)
        if ((y -= list_height(c, style, i)) < 0) return i;
    *outside = 1;
    return c->count - 1;
}

typedef struct {
    u32 type, id, item, action, state;
    uintptr_t hwnd, dc;
    int rect[4];
    uintptr_t data;
} ListDraw;
static void list_paint_item(uintptr_t h, ListBox *c, u32 style, uintptr_t dc, int i, const int *r) {
    ListItem *item = c->items + i;
    int focus = GetFocus() == h && i == c->caret, enabled = IsWindowEnabled(h);
    if (list_drawn(style)) {
        ListDraw d = {2, GetWindowLongPtrW(h, -12), i, ODA_ALL,
                      (item->selected ? ODS_SELECTED : 0) | (focus ? ODS_FOCUS : 0) | (enabled ? 0 : ODS_DISABLED),
                      h, dc, {r[0], r[1], r[2], r[3]}, item->data};
        SetTextColor(dc, GetSysColor(item->selected ? 14 : enabled ? 8 : 17));
        SetBkColor(dc, GetSysColor(item->selected ? 13 : 5));
        SendMessageW(list_parent(h), 0x2b, d.id, (uintptr_t)&d);
        return;
    }
    int text[] = {r[0] + 4, r[1], r[2], r[3]};
    SetBkMode(dc, 1);
    if (item->selected) legacy_box(dc, r[0], r[1], r[2] - r[0], r[3] - r[1], GetSysColor(13));
    u32 old = SetTextColor(dc, GetSysColor(item->selected ? 14 : enabled ? 8 : 17));
    // Single line, centred, tabs expanded, no accelerator prefix.
    if (item->text) DrawTextW(dc, item->text, -1, text, 0x864);
    SetTextColor(dc, old);
}
static void list_draw(uintptr_t h, uintptr_t target, ListBox *c) {
    u32 style = list_style(h);
    int width, height = list_client(h, &width);
    if (width <= 0 || height <= 0 || width > 8192 || height > 8192) return;
    uintptr_t dc = CreateCompatibleDC(target), bitmap = dc ? CreateCompatibleBitmap(target, width, height) : 0;
    uintptr_t old = bitmap ? SelectObject(dc, bitmap) : 0;
    if (old) {
        uintptr_t font = c->font ? SelectObject(dc, c->font) : 0;
        SetTextColor(dc, GetSysColor(8));
        SetBkColor(dc, GetSysColor(5));
        uintptr_t brush = SendMessageW(list_parent(h), 0x134, dc, h); // WM_CTLCOLORLISTBOX
        int all[] = {0, 0, width, height}, r[4];
        FillRect(dc, all, brush ? brush : GetSysColorBrush(5));
        for (int i = c->top; i < c->count && list_rect(h, c, i, r); ++i) list_paint_item(h, c, style, dc, i, r);
        int last = list_last_top(c, style, height);
        if (last > 0) {
            int size = (int)((double)height * (c->count - last) / c->count);
            if (size < 16) size = 16 < height ? 16 : height;
            legacy_box(dc, width - LIST_BAR + 2, legacy_scale(c->top, 0, last, height - size), LIST_BAR - 4, size,
                       GetSysColor(16));
        }
        if (style & 0x800000 || GetWindowLongPtrW(h, -20) & 0x200) FrameRect(dc, all, GetSysColorBrush(16));
        BitBlt(target, 0, 0, width, height, dc, 0, 0, 0xcc0020);
        if (font) SelectObject(dc, font);
        SelectObject(dc, old);
    }
    if (bitmap) DeleteObject(bitmap);
    if (dc) DeleteDC(dc);
}
static void list_refresh(uintptr_t h, const ListBox *c) {
    if (!c->frozen) InvalidateRect(h, NULL, 0);
}
static void list_measure_font(ListBox *c) {
    uintptr_t dc = CreateCompatibleDC(0), old = dc && c->font ? SelectObject(dc, c->font) : 0;
    int r[4] = {0};
    if (dc) DrawTextW(dc, L"Xg", 2, r, 0x420); // single line, measure only
    if (old) SelectObject(dc, old);
    if (dc) DeleteDC(dc);
    c->line = r[3] > 0 ? r[3] : 16;
}
static int list_measure(uintptr_t h, const ListBox *c, int i, uintptr_t data) {
    struct { u32 type, id, item, width, height; uintptr_t data; } m = {2, GetWindowLongPtrW(h, -12), i, 0, c->line, data};
    list_client(h, (int *)&m.width);
    SendMessageW(list_parent(h), 0x2c, m.id, (uintptr_t)&m);
    return m.height && m.height < 4096 ? (int)m.height : c->line;
}

static void list_drop(uintptr_t h, ListBox *c, int i) {
    ListItem gone = c->items[i];
    --c->count;
    for (int k = i; k < c->count; ++k) c->items[k] = c->items[k + 1];
    if (list_drawn(list_style(h)) || gone.data) { // WM_DELETEITEM
        struct { u32 type, id, item; uintptr_t hwnd, data; } d = {2, GetWindowLongPtrW(h, -12), i, h, gone.data};
        SendMessageW(list_parent(h), 0x2d, d.id, (uintptr_t)&d);
    }
    if (gone.text) free(gone.text);
}
static int list_insert(uintptr_t h, ListBox *c, int at, uintptr_t value) {
    u32 style = list_style(h);
    if (at < 0) at = c->count;
    if (at > c->count) return LIST_ERR;
    if (c->count == c->room) {
        int room = c->room ? c->room * 2 : 32;
        ListItem *items = room <= LIST_ITEMS ? malloc(room * sizeof *items) : NULL;
        if (!items) return LIST_NOROOM;
        for (int i = 0; i < c->count; ++i) items[i] = c->items[i];
        if (c->items) free(c->items);
        c->items = items, c->room = room;
    }
    ListItem item = {.data = list_strings(style) ? 0 : value, .height = c->line};
    if (list_strings(style)) {
        const u16 *s = value ? (const u16 *)value : (const u16 *)L"";
        u32 n = 0;
        while (s[n]) ++n;
        if (!(item.text = malloc((n + 1) * sizeof *s))) return LIST_NOROOM;
        for (u32 i = 0; i <= n; ++i) item.text[i] = s[i];
    }
    for (int i = c->count; i > at; --i) c->items[i] = c->items[i - 1];
    c->items[at] = item;
    ++c->count;
    if (c->caret >= at && c->count > 1) ++c->caret;
    if (style & LBS_VARIABLE) {
        int height = list_measure(h, c, at, item.data);
        if (at < c->count) c->items[at].height = height;
    }
    return at;
}
static int list_add(uintptr_t h, ListBox *c, uintptr_t value) {
    int at = c->count;
    if (list_style(h) & LBS_SORT && list_strings(list_style(h)) && value)
        for (at = 0; at < c->count && list_compare(c->items[at].text, (const u16 *)value, 1) <= 0;) ++at;
    return list_insert(h, c, at, value);
}
static int list_find(uintptr_t h, const ListBox *c, int after, uintptr_t value, int whole) {
    int strings = list_strings(list_style(h));
    if (strings && !value) return LIST_ERR;
    if (after < -1 || after >= c->count) after = -1;
    for (int k = 1; k <= c->count; ++k) {
        int i = (after + k) % c->count;
        if (strings ? !list_compare((const u16 *)value, c->items[i].text, whole) : c->items[i].data == value) return i;
    }
    return LIST_ERR;
}
static void list_select(ListBox *c, int from, int to, int on) {
    if (from > to) { int t = from; from = to, to = t; }
    for (int i = from < 0 ? 0 : from; i <= to && i < c->count; ++i) c->items[i].selected = on;
}
static int list_current(const ListBox *c) {
    for (int i = 0; i < c->count; ++i)
        if (c->items[i].selected) return i;
    return LIST_ERR;
}
// The user picked an item with the mouse or the keyboard.
static void list_pick(uintptr_t h, ListBox *c, int i, int toggle, int range) {
    u32 style = list_style(h);
    if (i < 0 || i >= c->count) return;
    int moved = i != c->caret, was = c->items[i].selected;
    c->caret = i;
    list_show(h, c, i);
    if (style & LBS_NOSEL) {
        list_refresh(h, c);
        return;
    }
    if (style & LBS_EXTENDED && range && c->anchor >= 0) {
        list_select(c, 0, c->count - 1, 0);
        list_select(c, c->anchor, i, 1);
    } else {
        if (!toggle) list_select(c, 0, c->count - 1, 0);
        c->items[i].selected = !toggle || !was;
        c->anchor = i;
    }
    list_refresh(h, c);
    if (moved || !was || toggle || range) list_notify(h, 1); // LBN_SELCHANGE
}
static void list_key(uintptr_t h, ListBox *c, u32 key) {
    u32 style = list_style(h);
    int to = c->caret, page = 1, height = list_client(h, NULL);
    while (page < c->count - c->top && (height -= list_height(c, style, c->top + page)) > c->line) ++page;
    switch (key) {
    case 33: to -= page; break;
    case 34: to += page; break;
    case 35: to = c->count - 1; break;
    case 36: to = 0; break;
    case 37: case 38: --to; break;
    case 39: case 40: ++to; break;
    case 32:
        if (style & LBS_MULTIPLE) list_pick(h, c, c->caret, 1, 0);
        return;
    default: return;
    }
    if (to >= c->count) to = c->count - 1;
    if (to < 0) to = 0;
    if (style & LBS_MULTIPLE) { // Only the focus moves.
        c->caret = to;
        list_show(h, c, to);
        list_refresh(h, c);
    } else list_pick(h, c, to, 0, GetKeyState(16) < 0);
}

static intptr_t list_message(uintptr_t h, ListBox *c, u32 m, uintptr_t w, uintptr_t l) {
    u32 style = list_style(h);
    int i = (int)w, valid = i >= 0 && i < c->count;
    ListItem *item = valid ? c->items + i : NULL;
    switch (m) {
    case 0x180: i = list_add(h, c, l); goto changed;
    case 0x181: i = list_insert(h, c, i, l); goto changed;
    case 0x182:
        if (!valid) return LIST_ERR;
        list_drop(h, c, i);
        if (c->caret >= c->count) c->caret = c->count ? c->count - 1 : 0;
        list_scroll(h, c, c->top);
        i = c->count;
        goto changed;
    case 0x183: list_select(c, w, l, (int)w <= (int)l); i = 0; goto changed; // LB_SELITEMRANGEEX
    case 0x184:
        while (c->count) list_drop(h, c, c->count - 1);
        c->top = c->caret = 0, c->anchor = -1;
        i = 0;
        goto changed;
    case 0x185:
        if (!list_many(style) || ((int)l != -1 && (int)l >= c->count)) return LIST_ERR;
        if ((int)l == -1) list_select(c, 0, c->count - 1, !!w);
        else list_select(c, l, l, !!w), c->caret = c->anchor = l;
        i = 0;
        goto changed;
    case 0x186:
        if (list_many(style)) return LIST_ERR;
        list_select(c, 0, c->count - 1, 0);
        if (valid && !(style & LBS_NOSEL)) item->selected = 1, c->caret = c->anchor = i, list_show(h, c, i);
        else i = LIST_ERR;
        goto changed;
    case 0x187: return item ? item->selected : LIST_ERR;
    case 0x188: return list_many(style) ? c->caret : list_current(c);
    case 0x189: case 0x18a: {
        if (!item) return LIST_ERR;
        if (!item->text) {
            if (m == 0x189 && l) *(uintptr_t *)l = item->data;
            return sizeof(uintptr_t);
        }
        int n = 0;
        for (; item->text[n]; ++n)
            if (m == 0x189 && l) ((u16 *)l)[n] = item->text[n];
        if (m == 0x189 && l) ((u16 *)l)[n] = 0;
        return n;
    }
    case 0x18b: return c->count;
    case 0x18c: case 0x18f: case 0x1a2:
        i = list_find(h, c, i, l, m == 0x1a2);
        return m == 0x18c && i >= 0 ? list_message(h, c, 0x186, i, 0) : i;
    case 0x18e: return c->top;
    case 0x190: case 0x191: {
        if (!list_many(style)) return LIST_ERR;
        int n = 0;
        for (int k = 0; k < c->count; ++k)
            if (c->items[k].selected) {
                if (m == 0x191 && (n >= (int)w || !l)) break;
                if (m == 0x191) ((int *)l)[n] = k;
                ++n;
            }
        return n;
    }
    case 0x193: return c->extent;
    case 0x194: c->extent = i; return 0;
    case 0x192: case 0x195: case 0x1a5: case 0x1a6: return 0;
    case 0x197: if (!valid) return LIST_ERR; list_scroll(h, c, i); i = 0; goto changed;
    case 0x198: return l && (valid || !i) ? (list_rect(h, c, i, (int *)l), 1) : LIST_ERR;
    case 0x199: return item ? (intptr_t)item->data : LIST_ERR;
    case 0x19a: if (!item) return LIST_ERR; item->data = l; return 0;
    case 0x19b: list_select(c, (u16)l, (u16)(l >> 16), !!w); i = 0; goto changed;
    case 0x19c: c->anchor = i; return 0;
    case 0x19d: return c->anchor;
    case 0x19e: if (!valid) return LIST_ERR; c->caret = i; if (!l) list_show(h, c, i); i = 0; goto changed;
    case 0x19f: return c->caret;
    case 0x1a0:
        if (!(l & 0xffff) || (style & LBS_VARIABLE && !item)) return LIST_ERR;
        if (style & LBS_VARIABLE) item->height = l & 0xffff;
        else c->line = l & 0xffff;
        i = 0;
        goto changed;
    case 0x1a1: return style & LBS_VARIABLE && !item ? LIST_ERR : list_height(c, style, i);
    case 0x1a7:
        while (c->count > i && i >= 0) list_drop(h, c, c->count - 1);
        while (c->count < i) if (list_insert(h, c, -1, 0) < 0) return LIST_NOROOM;
        i = 0;
        goto changed;
    case 0x1a8: return c->room > c->count + i ? c->room : c->count + i;
    case 0x1a9: { // LB_ITEMFROMPOINT
        int outside;
        i = list_hit(h, c, (int16_t)(l >> 16), &outside);
        return (i & 0xffff) | (outside ? 65536 : 0);
    }
    }
    return LIST_ERR;
changed:
    list_refresh(h, c);
    return i;
}

static uintptr_t LEGACY_CALL list_proc_w(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    ListBox *c = (ListBox *)GetWindowLongPtrW(h, 0);
    if (m == 0x81) {
        if (!c) {
            if (!(c = malloc(sizeof *c))) return 0;
            *c = (ListBox){.anchor = -1};
            list_measure_font(c);
            SetWindowLongPtrW(h, 0, (uintptr_t)c);
        }
        return 1;
    }
    if (!c) return DefWindowProcW(h, m, w, l);
    if (m >= 0x180 && m <= 0x1a9) return list_message(h, c, m, w, l);
    switch (m) {
    case 1:
        if (list_style(h) & LBS_FIXED) c->line = list_measure(h, c, -1, 0);
        return 0;
    case 0x82:
        while (c->count) list_drop(h, c, c->count - 1);
        SetWindowLongPtrW(h, 0, 0);
        if (c->items) free(c->items);
        free(c);
        return 0;
    case 5: list_scroll(h, c, c->top); list_refresh(h, c); return 0;
    case 7: case 8: list_notify(h, m == 7 ? 4 : 5); list_refresh(h, c); return 0;
    case 0x0a: list_refresh(h, c); return 0;
    case 0x0b: c->frozen = !w; list_refresh(h, c); return 0;
    case 0x0f: case 0x318: {
        u32 paint[32];
        uintptr_t dc = w ? w : BeginPaint(h, paint);
        if (dc) list_draw(h, dc, c);
        if (dc && !w) EndPaint(h, paint);
        return 0;
    }
    case 0x14: return 1;
    case 0x30:
        c->font = w;
        if (!list_drawn(list_style(h))) list_measure_font(c);
        list_refresh(h, c);
        return 0;
    case 0x31: return c->font;
    case 0x87: return 0x81; // DLGC_WANTARROWS | DLGC_WANTCHARS
    case 0x100: list_key(h, c, w); return 0;
    case 0x102: {
        u16 text[2] = {w, 0};
        int i = w > 32 && list_strings(list_style(h)) ? list_find(h, c, c->caret, (uintptr_t)text, 0) : -1;
        if (i >= 0) list_pick(h, c, i, 0, 0);
        return 0;
    }
    case 0x20a: list_scroll(h, c, c->top - (int16_t)(w >> 16) / 40); list_refresh(h, c); return 0;
    case 0x200: case 0x201: case 0x203: {
        int width, height = list_client(h, &width), outside, x = (int16_t)l, y = (int16_t)(l >> 16);
        u32 style = list_style(h);
        if (m == 0x200 && !(w & 1)) return 0;
        if (m == 0x201) SetFocus(h);
        int last = list_last_top(c, style, height);
        if (last > 0 && x >= width - LIST_BAR) {
            list_scroll(h, c, legacy_scale(y, 0, height > 1 ? height - 1 : 1, last));
            list_refresh(h, c);
            return 0;
        }
        int i = list_hit(h, c, y, &outside);
        if (i < 0 || outside || (m == 0x200 && (list_many(style) || i == c->caret))) return 0;
        if (m == 0x203) list_notify(h, 2); // LBN_DBLCLK
        else list_pick(h, c, i, style & LBS_MULTIPLE || (style & LBS_EXTENDED && w & 8), w & 4);
        return 0;
    }
    }
    return DefWindowProcW(h, m, w, l);
}
// Strings of the A messages use the process's code page.
static uintptr_t LEGACY_CALL list_proc_a(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    int text = m == 0x180 || m == 0x181 || m == 0x18c || m == 0x18f || m == 0x1a2, get = m == 0x189 || m == 0x18a;
    if ((!text && !get) || (text && !l) || !list_strings(list_style(h))) return list_proc_w(h, m, w, l);
    if (text) {
        int n = MultiByteToWideChar(0, 0, (const char *)l, -1, NULL, 0);
        u16 *wide = n > 0 ? malloc(n * sizeof *wide) : NULL;
        if (!wide) return LIST_NOROOM;
        MultiByteToWideChar(0, 0, (const char *)l, -1, wide, n);
        uintptr_t result = list_proc_w(h, m, w, (uintptr_t)wide);
        free(wide);
        return result;
    }
    ListBox *c = (ListBox *)GetWindowLongPtrW(h, 0);
    if (!c || (int)w < 0 || (int)w >= c->count) return LIST_ERR;
    int n = WideCharToMultiByte(0, 0, c->items[w].text, -1, NULL, 0, NULL, NULL);
    if (m == 0x189 && l) WideCharToMultiByte(0, 0, c->items[w].text, -1, (char *)l, n, NULL, NULL);
    return n - 1;
}
