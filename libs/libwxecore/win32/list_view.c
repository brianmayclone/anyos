// SPDX-License-Identifier: MIT
// SysListView32: items in columns, lists or icons, with images, check boxes,
// selection, sorting and items that the program supplies while they are drawn.
// It is an ordinary window procedure in the process, so programs can replace
// or derive it.
#include "control_kit.h"
#include "list_view.h"
#include "list_view_model.h"
#include "list_view_draw.h"

enum { HIT_NOWHERE = 1, HIT_ICON = 2, HIT_LABEL = 4, HIT_STATE = 8, HIT_ABOVE = 8, HIT_BELOW = 16, HIT_RIGHT = 32, HIT_LEFT = 64 };
typedef struct { int x, y; u32 flags; int item, sub, group; } Hit; // LVHITTESTINFO, older ones end earlier
DISPATCH_IMPORT u32 __stdcall GetTickCount(void);

static Hit hit_test(uintptr_t h, List *t, int x, int y) {
    int r[4] = {0};
    GetClientRect(h, r);
    Hit hit = {.x = x, .y = y, .item = -1};
    hit.flags = (y < 0 ? HIT_ABOVE : y >= r[3] ? HIT_BELOW : 0) | (x < 0 ? HIT_LEFT : x >= r[2] ? HIT_RIGHT : 0);
    if (hit.flags) return hit;
    hit.flags = HIT_NOWHERE;
    const Layout a = layout(h, t);
    if (x >= a.width || y < a.head || y >= a.head + a.height) return hit;
    int i;
    if (a.view == VIEW_LIST) {
        const int within = y / a.cell_height;
        if (within >= a.per_line) return hit;
        i = (t->top + x / a.cell_width) * a.per_line + within;
    } else {
        const int within = a.view == VIEW_REPORT ? 0 : x / a.cell_width;
        if (within >= a.per_line) return hit;
        i = (t->top + (y - a.head) / a.cell_height) * a.per_line + within;
    }
    if (i >= t->count) return hit;
    const Area c = area_of(t, &a, i);
    if (a.view == VIEW_REPORT) {
        if (x >= c.x + c.width) return hit;
        for (int k = 0, left = c.x; k < t->column_count; ++k) {
            const int at = column_at(t, k);
            if (!has_column(t, at)) continue;
            if (x >= left && x < left + t->columns[at].width) hit.sub = at;
            left += t->columns[at].width;
        }
    }
    hit.item = i;
    if (hit.sub) {
        hit.flags = HIT_LABEL;
        return hit;
    }
    u16 buffer[TEXT_LIMIT];
    Shown v;
    const int left = a.view == VIEW_REPORT ? c.x + column_left(t, 0) : c.x;
    if (!look_up(h, i, 0, &v, buffer) || !(t = list_of(h))) return hit.item = -1, hit;
    if (a.view == VIEW_ICON) {
        hit.flags = y - c.y < a.label_top ? HIT_ICON : HIT_LABEL;
        return hit;
    }
    const Parts p = parts_of(t, left, v.indent);
    if (x < p.icon && checks(t)) hit.flags = HIT_STATE;
    else if (x < p.label) hit.flags = HIT_ICON;
    else if (x < p.label + text_width(control_font(t->scale, t->font), v.text, NULL) + 2 * control_px(t->scale, TEXT_MARGIN) || t->extended & EX_FULLROW) hit.flags = HIT_LABEL;
    else hit.flags = HIT_NOWHERE;
    return hit;
}
// Is this a place that selects the item?
static int on_item(const List *t, const Hit *hit) {
    return hit->item >= 0 && hit->flags != HIT_NOWHERE && (!hit->sub || t->extended & EX_FULLROW);
}

// ── Rectangles and searches ──
static int item_rect(uintptr_t h, List *t, int i, int sub, int part, int *r) {
    if (!r || !valid(t, i)) return 0;
    const Layout a = layout(h, t);
    const Area c = area_of(t, &a, i);
    r[0] = c.x, r[1] = c.y, r[2] = c.x + c.width, r[3] = c.y + c.height;
    if (a.view == VIEW_REPORT && (sub || part)) {
        if (!has_column(t, sub)) return 0;
        r[0] += column_left(t, sub), r[2] = r[0] + t->columns[sub].width;
    }
    if (a.view == VIEW_ICON) {
        const int split = c.y + (a.label_top < c.height ? a.label_top : c.height);
        if (part == 1) r[3] = split;
        if (part == 2) r[1] = split;
        return 1;
    }
    if (sub || !part) return 1;
    const Parts p = parts_of(t, r[0], t->rows ? t->rows[i]->indent : 0);
    if (part == 1) r[0] = p.icon, r[2] = p.label;
    else if (part == 2) r[0] = p.label;
    else r[0] = p.icon;
    return 1;
}
static int next_item(uintptr_t h, List *t, int from, u32 flags) {
    const u32 wanted = flags & 0xf;
    int step = 1;
    if (flags & 0xf00) {
        const Layout a = layout(h, t);
        const int across = a.view == VIEW_LIST ? a.per_line : 1, down = a.view == VIEW_LIST ? 1 : a.per_line;
        step = flags & 0x100 ? -down : flags & 0x200 ? down : flags & 0x400 ? -across : across;
        if (a.view == VIEW_REPORT && flags & 0xc00) return -1;
    } else if (flags & 0x20) step = -1; // LVNI_PREVIOUS
    for (int i = from + step; i >= 0 && i < t->count; i += step)
        if ((state_of(t, i) & wanted) == wanted) return i;
    return -1;
}
static int starts_with(const u16 *text, const u16 *start, int whole) {
    int i = 0;
    for (; start[i]; ++i) if (!same_letter(text[i], start[i])) return 0;
    return !whole || !text[i];
}
static __declspec(noinline) int find_text(uintptr_t h, int from, const u16 *text, int whole, int wrap) {
    u16 buffer[TEXT_LIMIT];
    const List *t = list_of(h);
    const int count = t->count;
    for (int n = 0, i = from; n < count; ++n) {
        if (++i >= count) {
            if (!wrap) return -1;
            i = 0;
        }
        Shown v;
        if (!look_up(h, i, 0, &v, buffer)) return -1;
        if (starts_with(v.text, text, whole)) return i;
    }
    return -1;
}
typedef struct { u32 flags; const void *text; uintptr_t data; int x, y; u32 key; } Search; // LVFINDINFOW
static int find_item(uintptr_t h, const List *t, int from, const Search *s, int ansi) {
    if (!s) return -1;
    if (s->flags & 1) { // LVFI_PARAM
        for (int i = from + 1; i < t->count; ++i) if (data_of(t, i) == s->data) return i;
        return -1;
    }
    u16 *text = s->flags & 10 && s->text ? copy_text(s->text, ansi) : NULL;
    if (!text) return -1;
    const int found = find_text(h, from, text, !(s->flags & 8), s->flags & 0x20);
    release(text);
    return found;
}

// ── Columns ──
static int make_header(uintptr_t h, List *t) {
    if (t->header) return 1;
    // HDS_BUTTONS unless the program wants titles that do nothing.
    const u32 style = 0x40000000 | (style_of(h) & LVS_NOSORTHEADER ? 0 : 2);
    const uintptr_t made = CreateWindowExW(0, L"SysHeader32", NULL, style, 0, 0, 1, 1, h, 0, 0, NULL);
    if (!(t = list_of(h)) || !made) return 0;
    t->header = made;
    if (t->font) SendMessageW(made, 0x30, t->font, 0);
    if (t->small_images) SendMessageW(made, HDM_SETIMAGELIST, 0, t->small_images);
    return 1;
}
static HeaderItem title_of(const ListColumn *c) {
    HeaderItem to = {.text = c->text, .width = c->width, .image = c->image, .order = c->order,
                     .format = 0x4000 | (c->format & (HDF_ALIGN | HDF_IMAGE | HDF_IMAGE_RIGHT))};
    if (c->mask & LVCF_WIDTH) to.mask |= HDI_WIDTH;
    if (c->mask & LVCF_TEXT) to.mask |= HDI_TEXT;
    if (c->mask & LVCF_FORMAT) to.mask |= HDI_FORMAT;
    if (c->mask & LVCF_IMAGE) to.mask |= HDI_IMAGE, to.format |= HDF_IMAGE;
    if (c->mask & LVCF_ORDER) to.mask |= HDI_ORDER;
    return to;
}
static int insert_column(uintptr_t h, List *t, uintptr_t where, const ListColumn *from, int ansi) {
    if (!from || t->column_count >= COLUMN_LIMIT || !make_header(h, t) || !(t = list_of(h))) return -1;
    Column *columns = allocate((t->column_count + 1) * sizeof *columns);
    if (!columns) return -1;
    HeaderItem title = title_of(from);
    title.mask |= HDI_WIDTH;
    if (!(from->mask & LVCF_WIDTH) || title.width < 0) title.width = from->mask & LVCF_WIDTH ? 0 : 10;
    int at = (int)SendMessageW(t->header, ansi ? 0x1201 : HDM_INSERTITEMW, where, (uintptr_t)&title);
    if (at < 0 || at > t->column_count) return release(columns), -1;
    for (int i = 0; i < at; ++i) columns[i] = t->columns[i];
    for (int i = at; i < t->column_count; ++i) columns[i + 1] = t->columns[i];
    columns[at] = (Column){title.width, from->mask & LVCF_FORMAT ? from->format : 0, from->mask & LVCF_SUBITEM ? from->sub : at};
    release(t->columns);
    t->columns = columns;
    if (!t->known) t->ansi = ansi, t->known = 1;
    // Texts stay below the title they belong to.
    if (at < t->column_count++ && t->rows)
        for (int i = 0; i < t->count; ++i) {
            Row *row = t->rows[i];
            if (at >= row->count || !cell_of(row, row->count)) continue;
            for (int k = row->count - 1; k > at; --k) row->cells[k] = row->cells[k - 1];
            row->cells[at] = (Cell){0};
        }
    place_header(h, t);
    return at;
}
static int remove_column(uintptr_t h, List *t, uintptr_t at) {
    if (at >= (uintptr_t)t->column_count) return 0;
    SendMessageW(t->header, HDM_DELETEITEM, at, 0);
    --t->column_count;
    for (int i = (int)at; i < t->column_count; ++i) t->columns[i] = t->columns[i + 1];
    for (int i = 0; t->rows && i < t->count && t->column_count; ++i) {
        Row *row = t->rows[i];
        if (at >= (uintptr_t)row->count) continue;
        release(row->cells[at].text);
        for (int k = (int)at; k + 1 < row->count; ++k) row->cells[k] = row->cells[k + 1];
        row->cells[row->count - 1] = (Cell){0};
    }
    place_header(h, t);
    return 1;
}
static int set_width(uintptr_t h, List *t, uintptr_t at, int width) {
    if (view_of(h, t) != VIEW_REPORT) {
        if (width <= 0) return 0;
        t->cell_width = width;
        return 1;
    }
    if (at >= (uintptr_t)t->column_count) return 0;
    if (width < 0) { // LVSCW_AUTOSIZE, LVSCW_AUTOSIZE_USEHEADER
        const int by_title = width == -2;
        width = widest_text(h, (int)at);
        if (!(t = list_of(h)) || at >= (uintptr_t)t->column_count) return 0;
        width += 3 * control_px(t->scale, TEXT_MARGIN);
        if (!at) width += small_size(t, NULL) + checks(t);
        if (by_title) {
            u16 title[260];
            HeaderItem ask = {.mask = HDI_TEXT, .text = title, .capacity = 260};
            title[0] = 0;
            SendMessageW(t->header, HDM_GETITEMW, at, (uintptr_t)&ask);
            const int least = text_width(control_font(t->scale, t->font), title, NULL) + 5 * control_px(t->scale, TEXT_MARGIN);
            if (width < least) width = least;
        }
    }
    HeaderItem to = {.mask = HDI_WIDTH, .width = width};
    return (int)SendMessageW(t->header, HDM_SETITEMW, at, (uintptr_t)&to); // comes back as HDN_ITEMCHANGED
}
static int set_column(uintptr_t h, List *t, uintptr_t at, const ListColumn *from, int ansi) {
    if (at >= (uintptr_t)t->column_count || !from) return 0;
    if (from->mask & LVCF_FORMAT) t->columns[at].format = from->format;
    if (from->mask & LVCF_SUBITEM) t->columns[at].sub = from->sub;
    HeaderItem to = title_of(from);
    if (to.mask) SendMessageW(t->header, ansi ? 0x1204 : HDM_SETITEMW, at, (uintptr_t)&to);
    (void)h;
    return 1;
}
static int get_column(const List *t, uintptr_t at, ListColumn *out, int ansi) {
    if (at >= (uintptr_t)t->column_count || !out) return 0;
    HeaderItem ask = {.mask = HDI_IMAGE | HDI_ORDER | (out->mask & LVCF_TEXT ? HDI_TEXT : 0), .text = out->text, .capacity = out->capacity};
    SendMessageW(t->header, ansi ? 0x1203 : HDM_GETITEMW, at, (uintptr_t)&ask);
    if (out->mask & LVCF_FORMAT) out->format = t->columns[at].format;
    if (out->mask & LVCF_WIDTH) out->width = t->columns[at].width;
    if (out->mask & LVCF_SUBITEM) out->sub = t->columns[at].sub;
    if (out->mask & LVCF_IMAGE) out->image = ask.image;
    if (out->mask & LVCF_ORDER) out->order = ask.order;
    return 1;
}
// The header tells its parent, and the list passes it on to the program.
static uintptr_t from_header(uintptr_t h, List *t, uintptr_t w, HeaderNotice *n) {
    const int code = n->header.code + (n->header.code <= HDN_ITEMCHANGING - HDN_WIDE ? HDN_WIDE : 0);
    if (code == HDN_ITEMCHANGED && has_column(t, n->item)) {
        if (n->change && n->change->mask & HDI_WIDTH) t->columns[n->item].width = n->change->width;
        const Layout a = layout(h, t);
        scroll_to(t, &a, t->top, t->left);
        place_header(h, t);
        refresh(h, t);
    }
    if (code == HDN_DIVIDERDBLCLICK) set_width(h, t, n->item, -1);
    if (code == HDN_ITEMCLICK) tell_list(h, LVN_COLUMNCLICK, (ListNotice){.item = -1, .sub = n->item});
    return SendMessageW(GetWindowLongPtrW(h, -8), 0x4e, w, (uintptr_t)n);
}

// ── Messages ──
static uintptr_t get_item(uintptr_t h, List *t, ListItem *out, int ansi) {
    if (!out || !valid(t, out->index) || out->sub < 0) return 0;
    u16 buffer[TEXT_LIMIT];
    Shown v;
    if (out->mask & LVIF_TEXT || !t->rows || out->mask & LVIF_IMAGE) {
        if (!look_up(h, out->index, out->sub, &v, buffer) || !(t = list_of(h))) return 0;
        if (out->mask & LVIF_TEXT) give_text(v.text, out->text, out->capacity, ansi);
        if (out->mask & LVIF_IMAGE) out->image = v.image;
    }
    if (out->mask & LVIF_PARAM) out->data = data_of(t, out->index);
    if (out->mask & LVIF_STATE) out->state = state_of(t, out->index) & out->state_mask;
    if (out->mask & LVIF_INDENT) out->indent = t->rows ? t->rows[out->index]->indent : v.indent;
    return 1;
}
static uintptr_t get_text(uintptr_t h, List *t, uintptr_t i, ListItem *out, int ansi) {
    if (!out || !valid(t, (intptr_t)i) || out->sub < 0) return 0;
    u16 buffer[TEXT_LIMIT];
    Shown v;
    return look_up(h, (int)i, out->sub, &v, buffer) ? give_text(v.text, out->text, out->capacity, ansi) : 0;
}
static uintptr_t set_item(uintptr_t h, List *t, const ListItem *from, int ansi) {
    if (!from || !valid(t, from->index) || !t->rows || !assign(t->rows[from->index], from, ansi)) return 0;
    if (from->mask & LVIF_TEXT && !from->sub) t->cell_width = 0;
    refresh(h, t);
    return !(from->mask & LVIF_STATE) || from->sub || set_state(h, from->index, from->state_mask, from->state);
}
static uintptr_t recolor(u32 *slot, u32 color) {
    *slot = color;
    return 1;
}
static u32 color_of(u32 color, int system) { return color == DEFAULT_COLOR ? GetSysColor(system) : color; }

static uintptr_t message(uintptr_t h, List *t, u32 m, uintptr_t w, uintptr_t l) {
    const int i = (int)w;
    uintptr_t result = 1;
    switch (m) {
    case 0x1000: return color_of(t->back_color, COLOR_WINDOW);
    case 0x1023: return color_of(t->text_color, COLOR_TEXT);
    case 0x1025: return color_of(t->text_back, COLOR_WINDOW);
    case 0x1002: return w == 0 ? t->images : w == 1 ? t->small_images : t->state_images;
    case 0x1004: return t->count;
    case 0x1005: case 0x104b: return get_item(h, t, (ListItem *)l, m == 0x1005);
    case 0x1006: case 0x104c: return set_item(h, t, (const ListItem *)l, m == 0x1006);
    case 0x1007: case 0x104d: return (uintptr_t)(intptr_t)insert_item(h, (const ListItem *)l, m == 0x1007);
    case 0x1008: return remove_item(h, i, 0);
    case 0x1009: remove_all(h); return 1;
    case 0x100a: return t->callbacks;
    case 0x100c: return (uintptr_t)(intptr_t)next_item(h, t, i, (u32)l);
    case 0x100d: case 0x1053: return (uintptr_t)(intptr_t)find_item(h, t, i, (const Search *)l, m == 0x100d);
    case 0x100e: return l ? item_rect(h, t, i, 0, *(const int *)l, (int *)l) : 0;
    case 0x1038: return l ? item_rect(h, t, i, ((const int *)l)[1], *(const int *)l, (int *)l) : 0;
    case 0x1010: { // LVM_GETITEMPOSITION
        int r[4];
        if (!l || !item_rect(h, t, i, 0, 0, r)) return 0;
        ((int *)l)[0] = r[0], ((int *)l)[1] = r[1];
        return 1;
    }
    case 0x1011: case 0x1057: {
        u16 *text = copy_text((const void *)l, m == 0x1011);
        const int width = text_width(control_font(t->scale, t->font), text, NULL);
        release(text);
        return width;
    }
    case 0x1012: case 0x1039: { // LVM_HITTEST, LVM_SUBITEMHITTEST
        Hit *out = (Hit *)l;
        if (!out) return UINTPTR_MAX;
        const Hit hit = hit_test(h, t, out->x, out->y);
        const int plain = m == 0x1012 && hit.sub && (t = list_of(h)) && !(t->extended & EX_FULLROW);
        out->flags = plain ? HIT_NOWHERE : hit.flags, out->item = plain ? -1 : hit.item;
        if (m == 0x1039) out->sub = hit.sub;
        return (uintptr_t)(intptr_t)out->item;
    }
    case 0x1013: if (!valid(t, i)) return 0; show_item(h, t, i); return 1;
    case 0x1018: return 0; // LVM_GETEDITCONTROL
    case 0x1017: case 0x1076: return 0; // LVM_EDITLABEL
    case 0x1019: case 0x105f: return get_column(t, w, (ListColumn *)l, m == 0x1019);
    case 0x101a: case 0x1060: return set_column(h, t, w, (const ListColumn *)l, m == 0x101a);
    case 0x101b: case 0x1061: result = (uintptr_t)(intptr_t)insert_column(h, t, w, (const ListColumn *)l, m == 0x101b); break;
    case 0x101c: result = remove_column(h, t, w); break;
    case 0x101d: return view_of(h, t) != VIEW_REPORT ? (uintptr_t)layout(h, t).cell_width : has_column(t, i) ? (uintptr_t)t->columns[i].width : 0;
    case 0x101e: result = set_width(h, t, w, (int16_t)l); break;
    case 0x101f: // LVM_GETHEADER also works before the first column in report view.
        if (t->header || view_of(h, t) != VIEW_REPORT) return t->header;
        if (!make_header(h, t) || !(t = list_of(h))) return 0;
        place_header(h, t);
        return (t = list_of(h)) ? t->header : 0;
    case 0x1027: return view_of(h, t) == VIEW_ICON || view_of(h, t) == VIEW_SMALL ? 0 : t->top * layout(h, t).per_line;
    case 0x1028: { const Layout a = layout(h, t); return a.page * a.per_line; }
    case 0x102b: { // LVM_SETITEMSTATE
        const ListItem *to = (const ListItem *)l;
        if (!to) return 0;
        const u32 mask = to->state_mask, state = to->state;
        if (i != -1) return set_state(h, i, mask, state);
        for (int k = 0; (t = list_of(h)) && k < t->count; ++k) set_state(h, k, mask, state);
        return 1;
    }
    case 0x102c: return valid(t, i) ? state_of(t, i) & (u32)l : 0;
    case 0x102d: case 0x1073: return get_text(h, t, w, (ListItem *)l, m == 0x102d);
    case 0x102e: case 0x1074: { // LVM_SETITEMTEXT
        const ListItem *from = (const ListItem *)l;
        if (!from || !valid(t, i) || !t->rows || !set_text(t->rows[i], from->sub, from->text, m == 0x102e)) return 0;
        if (!from->sub) t->cell_width = 0;
        break;
    }
    case 0x1030: case 0x1051: return sort_items(h, (Order)l, w, m == 0x1051);
    case 0x1032: return selected_count(t);
    case 0x1033: { const Layout a = layout(h, t); return (u32)a.cell_width | (u32)a.cell_height << 16; }
    case 0x1037: return t->extended;
    case 0x103b: case 0x103a: return t->header ? SendMessageW(t->header, m == 0x103b ? HDM_GETORDERARRAY : HDM_SETORDERARRAY, w, l) : 0;
    case 0x1042: return (uintptr_t)(intptr_t)t->mark;
    case 0x1043: result = (uintptr_t)(intptr_t)t->mark, t->mark = valid(t, (intptr_t)l) ? (int)l : -1; return result;
    case 0x108f: return view_of(h, t);
    case 0x10b6: { // LVM_ISITEMVISIBLE
        const Layout a = layout(h, t);
        return valid(t, i) && i / a.per_line >= t->top && i / a.per_line < t->top + a.page;
    }
    case 0x2005: result = !t->ansi, t->ansi = !w, t->known = 1; return result;
    case 0x2006: return !t->ansi;
    case 0x1001: recolor(&t->back_color, (u32)l); break;
    case 0x1024: recolor(&t->text_color, (u32)l); break;
    case 0x1026: recolor(&t->text_back, (u32)l); break;
    case 0x1003: { // LVM_SETIMAGELIST
        uintptr_t *slot = w == 0 ? &t->images : w == 1 ? &t->small_images : &t->state_images;
        result = *slot, *slot = l;
        if (w == 1 && t->header) SendMessageW(t->header, HDM_SETIMAGELIST, 0, l);
        measure(h, t);
        t->cell_width = 0;
        break;
    }
    case 0x100b: t->callbacks = (u32)w; break;
    case 0x1014: { // LVM_SCROLL, in pixels but for lists
        const Layout a = layout(h, t);
        if (a.view == VIEW_LIST) scroll_to(t, &a, t->top + i, 0);
        else scroll_to(t, &a, t->top + (int)l / a.cell_height, t->left + i);
        place_header(h, t);
        break;
    }
    case 0x1015: case 0x102a: case 0x1016: break; // LVM_REDRAWITEMS, LVM_UPDATE, LVM_ARRANGE
    case 0x102f: if (!set_count(h, t, w)) return 0; break;
    case 0x1035: result = (u32)t->spacing_x | (u32)t->spacing_y << 16, t->spacing_x = (int16_t)l, t->spacing_y = (int16_t)(l >> 16); break;
    case 0x1036: { // LVM_SETEXTENDEDLISTVIEWSTYLE
        const u32 mask = w ? (u32)w : UINT32_MAX, had = t->extended;
        result = had, t->extended = (had & ~mask) | ((u32)l & mask);
        if (t->extended & ~had & EX_CHECKBOXES)
            for (int k = 0; t->rows && k < t->count; ++k)
                if (!(t->rows[k]->state & LVIS_STATEIMAGE)) t->rows[k]->state |= 0x1000;
        break;
    }
    case 0x108e: t->view = i > VIEW_LIST || i < 0 ? VIEW_ICON : i; t->top = t->left = 0; place_header(h, t); break;
    default: return 0;
    }
    if ((t = list_of(h))) refresh(h, t);
    return result;
}

// ── Pointer and keyboard ──
static u32 modifiers(void) { return (GetKeyState(18) < 0 ? 1 : 0) | (GetKeyState(17) < 0 ? 2 : 0) | (GetKeyState(16) < 0 ? 4 : 0); }
static uintptr_t tell_hit(uintptr_t h, int code, const Hit *hit) {
    return tell_list(h, code, (ListNotice){.item = hit->item, .sub = hit->sub, .x = hit->x, .y = hit->y, .keys = modifiers(),
                                           .data = data_of(list_of(h), hit->item)});
}
static void toggle_check(uintptr_t h, int i) {
    const List *t = list_of(h);
    const u32 state = state_of(t, i) & LVIS_STATEIMAGE;
    if (t->extended & EX_CHECKBOXES) set_state(h, i, LVIS_STATEIMAGE, state == 0x2000 ? 0x1000 : 0x2000);
}
static void choose(uintptr_t h, int i, int extend, int toggle) {
    List *t = list_of(h);
    if (style_of(h) & LVS_SINGLESEL) extend = toggle = 0;
    if (extend) {
        select_range(h, valid(t, t->mark) ? t->mark : 0, i, toggle);
        set_state(h, i, LVIS_FOCUSED, LVIS_FOCUSED);
    } else if (toggle) {
        set_state(h, i, LVIS_SELECTED | LVIS_FOCUSED, (~state_of(t, i) & LVIS_SELECTED) | LVIS_FOCUSED);
        if ((t = list_of(h))) t->mark = i;
    } else {
        select_only(h, i);
    }
}
static int drag_bar(uintptr_t h, List *t, int x, int y, int start) {
    const Layout a = layout(h, t);
    if (start) t->grabbed = a.bar_right && x >= a.width ? 1 : a.bar_below && y >= a.head + a.height && a.view == VIEW_REPORT ? 2 :
                            a.bar_below && a.view == VIEW_LIST && y >= a.height - BAR ? 3 : 0;
    if (!t->grabbed) return 0;
    const int along = t->grabbed == 1 ? y : x, length = t->grabbed == 1 ? a.height + a.head : a.width;
    const double part = length > 1 ? (double)(along < 0 ? 0 : along) / (length - 1) : 0;
    if (t->grabbed == 2) scroll_to(t, &a, t->top, (int)(part * (a.total_width - a.width)));
    else scroll_to(t, &a, (int)(part * (a.lines - a.page) + 0.5), t->left);
    if (t->grabbed == 2) place_header(h, t);
    refresh(h, t);
    return 1;
}
static void press(uintptr_t h, List *t, u32 m, uintptr_t l) {
    const int x = (int16_t)l, y = (int16_t)(l >> 16), left = m != 0x204 && m != 0x206;
    if (left && drag_bar(h, t, x, y, 1)) {
        SetCapture(h);
        return;
    }
    if (GetFocus() != h) SetFocus(h);
    if (!(t = list_of(h))) return;
    const Hit hit = hit_test(h, t, x, y);
    if (!(t = list_of(h))) return;
    const u32 keys = modifiers();
    const int on = on_item(t, &hit);
    t->later = t->pressed = -1;
    if (m == 0x203) {
        if (!tell_hit(h, NM_DBLCLK, &hit) && on && (t = list_of(h)) && valid(t, hit.item) && !(t->extended & EX_ONECLICK))
            tell_hit(h, LVN_ITEMACTIVATE, &hit);
        return;
    }
    if (left && hit.flags == HIT_STATE && t->extended & EX_CHECKBOXES) {
        toggle_check(h, hit.item);
        return;
    }
    t->start_x = x, t->start_y = y, t->button = left ? 1 : 2;
    if (on) {
        t->pressed = hit.item;
        const int chosen = state_of(t, hit.item) & LVIS_SELECTED;
        // A press on a selected item may begin to drag all of them.
        if (chosen && !(keys & 6)) {
            t->later = left ? hit.item : -1;
            set_state(h, hit.item, LVIS_FOCUSED, LVIS_FOCUSED);
        } else if (left || !chosen) {
            choose(h, hit.item, left && keys & 4, left && keys & 2);
        }
    } else if (!(keys & 6)) {
        select_range(h, -1, -1, 0);
    }
    if (left && list_of(h)) SetCapture(h);
}
static void drag(uintptr_t h, List *t, uintptr_t w, uintptr_t l) {
    const int x = (int16_t)l, y = (int16_t)(l >> 16), dx = x - t->start_x, dy = y - t->start_y;
    if (t->grabbed) {
        drag_bar(h, t, x, y, 0);
        return;
    }
    if (t->pressed < 0 || !(w & (t->button == 1 ? 1 : 2)) || (dx > -4 && dx < 4 && dy > -4 && dy < 4)) return;
    const Hit from = {.x = t->start_x, .y = t->start_y, .item = t->pressed};
    t->pressed = t->later = -1;
    if (GetCapture() == h) ReleaseCapture();
    if ((t = list_of(h)) && valid(t, from.item)) tell_hit(h, t->button == 1 ? LVN_BEGINDRAG : LVN_BEGINRDRAG, &from);
}
static int let_go(uintptr_t h, List *t, u32 m, uintptr_t l) {
    const int later = t->later, left = m == 0x202, grabbed = t->grabbed;
    t->pressed = t->later = -1, t->grabbed = 0;
    if (left && GetCapture() == h) ReleaseCapture();
    if (grabbed || !(t = list_of(h))) return 1;
    if (valid(t, later)) select_only(h, later);
    if (!(t = list_of(h))) return 1;
    const Hit hit = hit_test(h, t, (int16_t)l, (int16_t)(l >> 16));
    if (!(t = list_of(h))) return 1;
    const int on = on_item(t, &hit), once = t->extended & EX_ONECLICK;
    if (tell_hit(h, left ? NM_CLICK : NM_RCLICK, &hit)) return 1;
    if (left && on && once && (t = list_of(h)) && valid(t, hit.item)) tell_hit(h, LVN_ITEMACTIVATE, &hit);
    return left;
}
static int key(uintptr_t h, List *t, u32 code) {
#pragma pack(push, 1)
    struct { NoticeHeader header; u16 key; u32 flags; } n = {.key = (u16)code};
#pragma pack(pop)
    if (tell(h, LVN_KEYDOWN, &n) || !(t = list_of(h))) return 1;
    const Layout a = layout(h, t);
    const int columns = a.view == VIEW_LIST, sideways = columns ? a.per_line : 1, down = columns ? 1 : a.per_line;
    int i = t->focus;
    const u32 keys = modifiers();
    switch (code) {
    case 13:
        tell_plain(h, NM_RETURN);
        if ((t = list_of(h)) && valid(t, t->focus) && state_of(t, t->focus) & LVIS_SELECTED)
            tell_hit(h, LVN_ITEMACTIVATE, &(Hit){.item = t->focus});
        return 1;
    case 32:
        if (!valid(t, i)) return 1;
        if (t->extended & EX_CHECKBOXES) toggle_check(h, i);
        else choose(h, i, 0, keys & 2);
        return 1;
    case 33: i -= a.page * a.per_line; break;
    case 34: i += a.page * a.per_line; break;
    case 35: i = t->count - 1; break;
    case 36: i = 0; break;
    case 37: case 39:
        if (a.view == VIEW_REPORT) {
            scroll_to(t, &a, t->top, t->left + (code == 37 ? -30 : 30));
            place_header(h, t);
            refresh(h, t);
            return 1;
        }
        i += code == 37 ? -sideways : sideways;
        break;
    case 38: i -= down; break;
    case 40: i += down; break;
    default: return 0;
    }
    if (i >= t->count) i = t->count - 1;
    if (i < 0) i = 0;
    if (!valid(t, i)) return 1;
    if (keys & 2 && !(keys & 4)) set_state(h, i, LVIS_FOCUSED, LVIS_FOCUSED);
    else choose(h, i, keys & 4, 0);
    if ((t = list_of(h)) && valid(t, i)) show_item(h, t, i);
    return 1;
}
// Typing goes to the next item with that beginning.
static void typed(uintptr_t h, List *t, u16 c) {
    const u32 now = GetTickCount();
    if (c < 32 || (c == ' ' && !t->typed_count)) return;
    if (now - t->typed_at > 1000 || t->typed_count >= 31) t->typed_count = 0;
    t->typed_at = now;
    int same = t->typed_count == 1 && same_letter(t->typed[0], c);
    if (!same) t->typed[t->typed_count++] = c;
    t->typed[t->typed_count] = 0;
    u16 text[32];
    for (int i = 0; i < 32; ++i) text[i] = t->typed[i];
    const int found = find_text(h, t->focus - (t->typed_count > 1 ? 1 : 0), text, 0, 1);
    if (found < 0) return;
    choose(h, found, 0, 0);
    if ((t = list_of(h)) && valid(t, found)) show_item(h, t, found);
}

uintptr_t __stdcall wxe_list_view_proc(uintptr_t h, u32 m, uintptr_t w, uintptr_t l) {
    List *t = list_of(h);
    if (m == 1) {
        if (!t && !(t = allocate(sizeof *t))) return UINTPTR_MAX;
        *t = (List){.scale = control_scale(h), .view = -1, .focus = -1, .mark = -1, .pressed = -1, .later = -1,
                    .text_color = DEFAULT_COLOR, .back_color = DEFAULT_COLOR, .text_back = DEFAULT_COLOR};
        SetWindowLongPtrW(h, 0, (uintptr_t)t);
        measure(h, t);
        return 0;
    }
    if (!t) return DefWindowProcW(h, m, w, l);
    if ((m >= 0x1000 && m < 0x1100) || m == 0x2005 || m == 0x2006) return message(h, t, m, w, l);
    switch (m) {
    case 2: remove_all(h); return 0;
    case 0x82:
        SetWindowLongPtrW(h, 0, 0);
        dispose_control_font(t->scale);
        for (int i = 0; t->rows && i < t->count; ++i) free_row(t->rows[i]);
        release(t->rows), release(t->states), release(t->columns), release(t);
        return 0;
    case 0x4e: // WM_NOTIFY
        if (l && ((const NoticeHeader *)l)->hwnd == t->header && t->header) return from_header(h, t, w, (HeaderNotice *)l);
        break;
    case 5: {
        const Layout a = layout(h, t);
        scroll_to(t, &a, t->top, t->left);
        place_header(h, t);
        refresh(h, t);
        return 0;
    }
    case 7: case 8:
        if (m == 7 && t->focus < 0 && t->count) t->focus = 0;
        refresh(h, t);
        tell_plain(h, m == 7 ? NM_SETFOCUS : NM_KILLFOCUS);
        return 0;
    case 0x0a: refresh(h, t); return 0;
    case 0x0b: t->frozen = !w; refresh(h, t); return 0;
    case 0x0f: case 0x318: {
        uintptr_t paint[32], dc = w ? w : BeginPaint(h, paint);
        if (dc) draw(h, dc);
        if (dc && !w) EndPaint(h, paint);
        return 0;
    }
    case 0x14: return 1;
    case 0x30:
        t->font = w, t->height = t->cell_width = 0;
        measure(h, t);
        if (t->header) SendMessageW(t->header, 0x30, w, l);
        place_header(h, t);
        refresh(h, t);
        return 0;
    case 0x31: return control_font(t->scale, t->font);
    case 0x7d: place_header(h, t); refresh(h, t); return 0; // WM_STYLECHANGED
    case 0x87: return 0x81; // DLGC_WANTARROWS | DLGC_WANTCHARS
    case 0x100: if (key(h, t, (u32)w)) return 0; break;
    case 0x102: typed(h, t, (u16)w); return 0;
    case 0x200: drag(h, t, w, l); return 0;
    case 0x201: case 0x203: case 0x204: press(h, t, m, l); return 0;
    case 0x202: case 0x205: if (let_go(h, t, m, l)) return 0; break;
    case 0x215: t->grabbed = 0; return 0;
    case 0x20a: case 0x20e: { // WM_MOUSEWHEEL, WM_MOUSEHWHEEL
        const Layout a = layout(h, t);
        const int steps = (int16_t)(w >> 16) / 40;
        scroll_to(t, &a, m == 0x20a ? t->top - steps : t->top, m == 0x20e ? t->left + steps * 10 : t->left);
        place_header(h, t);
        refresh(h, t);
        return 0;
    }
    }
    return DefWindowProcW(h, m, w, l);
}
