// SPDX-License-Identifier: MIT
// SysListView32: its records, items, columns and texts. Included by
// list_view.c. A handler of the program may change or destroy the list, so
// everything is looked up again after each notification.
#pragma once
#include "list_toolbar_metrics.h"
#include "header_control.h"

enum { ITEM_LIMIT = 1 << 20, VIRTUAL_LIMIT = 1 << 26, COLUMN_LIMIT = 1024, BAR = 8, CHECK = 18 };
enum { VIEW_ICON, VIEW_REPORT, VIEW_SMALL, VIEW_LIST };
enum { LVS_SINGLESEL = 4, LVS_SHOWSELALWAYS = 8, LVS_SORTUP = 0x10, LVS_SORTDOWN = 0x20, LVS_EDITLABELS = 0x200,
       LVS_OWNERDRAW = 0x400, LVS_VIRTUAL = 0x1000, LVS_NOCOLUMNHEADER = 0x4000, LVS_NOSORTHEADER = 0x8000 };
enum { EX_GRIDLINES = 1, EX_CHECKBOXES = 4, EX_FULLROW = 0x20, EX_ONECLICK = 0x40 };
enum { LVIF_TEXT = 1, LVIF_IMAGE = 2, LVIF_PARAM = 4, LVIF_STATE = 8, LVIF_INDENT = 16, LVIF_KEEP = 0x1000 };
enum { LVIS_FOCUSED = 1, LVIS_SELECTED = 2, LVIS_CUT = 4, LVIS_DROP = 8, LVIS_OVERLAY = 0xf00, LVIS_STATEIMAGE = 0xf000 };
enum { LVCF_FORMAT = 1, LVCF_WIDTH = 2, LVCF_TEXT = 4, LVCF_SUBITEM = 8, LVCF_IMAGE = 16, LVCF_ORDER = 32 };
enum { LVN_ITEMCHANGING = -100, LVN_ITEMCHANGED = -101, LVN_INSERTITEM = -102, LVN_DELETEITEM = -103, LVN_DELETEALLITEMS = -104,
       LVN_COLUMNCLICK = -108, LVN_BEGINDRAG = -109, LVN_BEGINRDRAG = -111, LVN_ITEMACTIVATE = -114, LVN_GETDISPINFO = -150,
       LVN_KEYDOWN = -155, WIDE_CODES = 27 };
#define DEFAULT_COLOR 0xff000000u

typedef struct {
    u32 mask;
    int index, sub;
    u32 state, state_mask;
    void *text;
    int capacity, image;
    uintptr_t data;
    int indent, group;
    u32 columns;
    void *column_ids, *formats;
    int group_index;
} ListItem; // LVITEMW. Older programs pass a shorter one without the last fields.
typedef struct { u32 mask; int format, width; void *text; int capacity, sub, image, order; } ListColumn; // LVCOLUMNW
typedef struct { NoticeHeader header; ListItem item; } TextNotice; // NMLVDISPINFOW
typedef struct {
    NoticeHeader header;
    int item, sub;
    u32 state, old_state, changed;
    int x, y;
    uintptr_t data;
    u32 keys;
} ListNotice; // NMITEMACTIVATE, which starts like NMLISTVIEW
#ifdef _M_X64
_Static_assert(sizeof(ListItem) == 88 && sizeof(TextNotice) == 112 && offsetof(ListNotice, data) == 56, "list view records");
#else
_Static_assert(sizeof(ListItem) == 60 && sizeof(TextNotice) == 72 && offsetof(ListNotice, data) == 40, "list view records");
#endif

typedef struct { u16 *text; int image; uint8_t asks, asks_image; } Cell;
typedef struct { uintptr_t data; u32 state; int indent, count; Cell *cells; } Row;
typedef struct { int width, format, sub; } Column;
typedef struct {
    Row **rows;  // NULL in a virtual list, whose program keeps the items
    uint8_t *states;  // of a virtual list
    Column *columns;
    int count, room, column_count, ansi, known; // known: the character set is settled
    int view, top, left, line, height, cell_width, spacing_x, spacing_y;
    int focus, mark, frozen, updating;
    u32 extended, text_color, back_color, text_back, callbacks;
    ControlScale scale;
    uintptr_t font, images, small_images, state_images, header;
    int pressed, button, start_x, start_y, later, grabbed; // pointer
    u16 typed[32];
    int typed_count;
    u32 typed_at;
} List;

static List *list_of(uintptr_t h) { return (List *)GetWindowLongPtrW(h, 0); }
static int is_virtual(uintptr_t h) { return !!(style_of(h) & LVS_VIRTUAL); }
static int view_of(uintptr_t h, const List *t) { return t->view >= 0 ? t->view : (int)(style_of(h) & 3); }
static int valid(const List *t, intptr_t i) { return i >= 0 && i < t->count; }
static int has_column(const List *t, intptr_t i) { return i >= 0 && i < t->column_count; }
static u32 state_of(const List *t, int i) {
    u32 state = t->rows ? t->rows[i]->state : t->states ? t->states[i] : 0;
    return state | (i == t->focus ? LVIS_FOCUSED : 0);
}
static uintptr_t data_of(const List *t, int i) { return t->rows && valid(t, i) ? t->rows[i]->data : 0; }
static void refresh(uintptr_t h, const List *t) { if (!t->frozen) InvalidateRect(h, NULL, 0); }

static uintptr_t tell_list(uintptr_t h, int code, ListNotice n) { return tell(h, code, &n); }

// ── Items ──
static Cell *cell_of(Row *row, int sub) {
    if (sub < 0 || sub >= COLUMN_LIMIT) return NULL;
    if (sub >= row->count) {
        const int count = sub < 4 ? 4 : sub + 4;
        Cell *cells = allocate(count * sizeof *cells);
        if (!cells) return NULL;
        for (int i = 0; i < row->count; ++i) cells[i] = row->cells[i];
        release(row->cells);
        row->cells = cells, row->count = count;
    }
    return &row->cells[sub];
}
static int set_text(Row *row, int sub, const void *text, int ansi) {
    Cell *cell = cell_of(row, sub);
    u16 *copy = cell && !is_callback(text) ? copy_text(text, ansi) : NULL;
    if (!cell || (!copy && !is_callback(text))) return 0;
    release(cell->text);
    cell->text = copy, cell->asks = !copy;
    return 1;
}
static void free_row(Row *row) {
    for (int i = 0; i < row->count; ++i) release(row->cells[i].text);
    release(row->cells);
    release(row);
}
// Everything but the selection and the focus, which the program hears about.
static int assign(Row *row, const ListItem *from, int ansi) {
    if (from->mask & LVIF_TEXT && !set_text(row, from->sub, from->text, ansi)) return 0;
    if (from->mask & LVIF_IMAGE) {
        Cell *cell = cell_of(row, from->sub);
        if (!cell) return 0;
        cell->image = from->image, cell->asks_image = from->image == -1; // I_IMAGECALLBACK
    }
    if (from->sub) return 1;
    if (from->mask & LVIF_PARAM) row->data = from->data;
    if (from->mask & LVIF_INDENT) row->indent = from->indent < 0 ? 0 : from->indent;
    return 1;
}

typedef struct { const u16 *text; int image, indent; u32 state; } Shown;
// What the list shows for one cell. The program supplies whatever it did not
// store. `buffer` has room for TEXT_LIMIT characters. 0: the list has changed.
static __declspec(noinline) int ask(uintptr_t h, int i, int sub, u32 mask, Shown *out, u16 *buffer) {
    List *t = list_of(h);
    char bytes[TEXT_LIMIT];
    bytes[0] = 0, buffer[0] = 0;
    TextNotice n = {.item = {.mask = mask, .index = i, .sub = sub, .text = t->ansi ? (void *)bytes : (void *)buffer,
                             .capacity = TEXT_LIMIT, .state_mask = t->callbacks, .data = data_of(t, i)}};
    const int count = t->count, ansi = t->ansi;
    tell(h, ansi ? LVN_GETDISPINFO : LVN_GETDISPINFO - WIDE_CODES, &n);
    if (!(t = list_of(h)) || t->count != count) return 0;
    if (mask & LVIF_IMAGE) out->image = n.item.image;
    if (mask & LVIF_INDENT) out->indent = n.item.indent;
    if (mask & LVIF_STATE) out->state = (out->state & ~t->callbacks) | (n.item.state & t->callbacks);
    if (mask & LVIF_TEXT) {
        // The program may name a text of its own instead of filling the buffer.
        const void *text = n.item.text;
        if (!text || is_callback(text)) {
            buffer[0] = 0;
        } else if (ansi) {
            int length = MultiByteToWideChar(0, 0, text, -1, buffer, TEXT_LIMIT - 1);
            if (length <= 0) buffer[0] = 0;
        } else if (text != buffer) {
            give_text(text, buffer, TEXT_LIMIT, 0);
        }
        buffer[TEXT_LIMIT - 1] = 0;
        out->text = buffer;
    }
    if (n.item.mask & LVIF_KEEP && t->rows) {
        n.item.mask = mask & (LVIF_TEXT | LVIF_IMAGE), n.item.sub = sub;
        assign(t->rows[i], &n.item, ansi);
    }
    return 1;
}
static int look_up(uintptr_t h, int i, int sub, Shown *out, u16 *buffer) {
    static const u16 empty[] = {0};
    List *t = list_of(h);
    u32 mask = 0;
    *out = (Shown){.text = empty, .image = -1, .state = state_of(t, i)};
    if (!t->rows) {
        mask = LVIF_TEXT | (sub ? 0 : LVIF_IMAGE | LVIF_INDENT);
    } else {
        const Row *row = t->rows[i];
        const Cell *cell = sub < row->count ? &row->cells[sub] : NULL;
        out->indent = row->indent;
        out->image = cell ? cell->image : sub ? -1 : 0;
        if (cell && cell->text) out->text = cell->text;
        // A column that was never filled is asked for as well.
        if (cell && cell->text ? 0 : sub || (cell && cell->asks)) mask |= LVIF_TEXT;
        if (cell && cell->asks_image) mask |= LVIF_IMAGE, out->image = -1;
    }
    if (!sub && t->callbacks) mask |= LVIF_STATE;
    return !mask || ask(h, i, sub, mask, out, buffer);
}

// ── States ──
static int put_state(List *t, int i, u32 state) {
    if (t->rows) t->rows[i]->state = state & ~LVIS_FOCUSED;
    else if (t->states) t->states[i] = (uint8_t)(state & ~LVIS_FOCUSED);
    else return 0;
    return 1;
}
static int set_state(uintptr_t h, int i, u32 mask, u32 state) {
    List *t = list_of(h);
    if (!t || !valid(t, i)) return 0;
    if (state & mask & LVIS_SELECTED && style_of(h) & LVS_SINGLESEL)
        for (int k = 0; (t = list_of(h)) && k < t->count; ++k)
            if (k != i && state_of(t, k) & LVIS_SELECTED) set_state(h, k, LVIS_SELECTED, 0);
    if (!(t = list_of(h)) || !valid(t, i)) return 0;
    const u32 old = state_of(t, i), now = (old & ~mask) | (state & mask);
    if (old == now) return 1;
    ListNotice n = {.item = i, .state = now, .old_state = old, .changed = LVIF_STATE, .data = data_of(t, i)};
    if (!t->updating && tell_list(h, LVN_ITEMCHANGING, n)) return 0;
    if (!(t = list_of(h)) || !valid(t, i)) return 0;
    const int before = t->focus;
    put_state(t, i, now);
    if ((old ^ now) & LVIS_FOCUSED) t->focus = now & LVIS_FOCUSED ? i : -1;
    refresh(h, t);
    if (now & ~old & LVIS_FOCUSED && valid(t, before) && before != i)
        tell_list(h, LVN_ITEMCHANGED, (ListNotice){.item = before, .state = state_of(t, before), .changed = LVIF_STATE,
                                                   .old_state = state_of(t, before) | LVIS_FOCUSED, .data = data_of(t, before)});
    tell_list(h, LVN_ITEMCHANGED, n);
    return 1;
}
static void select_range(uintptr_t h, int from, int to, int keep) {
    if (from > to) { int other = from; from = to, to = other; }
    for (int i = 0;; ++i) {
        const List *t = list_of(h);
        if (!t || i >= t->count) return;
        const int inside = i >= from && i <= to;
        if (inside != !!(state_of(t, i) & LVIS_SELECTED) && (inside || !keep))
            set_state(h, i, LVIS_SELECTED, inside ? LVIS_SELECTED : 0);
    }
}
static void select_only(uintptr_t h, int i) {
    select_range(h, i, i, 0);
    set_state(h, i, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    List *t = list_of(h);
    if (t) t->mark = i;
}
static int selected_count(const List *t) {
    int n = 0;
    for (int i = 0; i < t->count; ++i) n += !!(state_of(t, i) & LVIS_SELECTED);
    return n;
}

// ── Insert, remove, sort ──
static int compare_texts(const u16 *a, const u16 *b) {
    for (;; ++a, ++b) {
        const u32 x = *a >= 'A' && *a <= 'Z' ? *a + 32u : *a, y = *b >= 'A' && *b <= 'Z' ? *b + 32u : *b;
        if (x != y || !x) return (int)x - (int)y;
    }
}
static int insert_item(uintptr_t h, const ListItem *from, int ansi) {
    List *t = list_of(h);
    if (!from || from->sub || from->index < 0 || is_virtual(h) || t->count >= ITEM_LIMIT) return -1;
    if (t->count == t->room) {
        const int room = t->room ? t->room * 2 : 64;
        Row **rows = allocate(room * sizeof *rows);
        if (!rows) return -1;
        for (int i = 0; i < t->count; ++i) rows[i] = t->rows[i];
        release(t->rows);
        t->rows = rows, t->room = room;
    }
    if (!t->known) t->ansi = ansi, t->known = 1;
    Row *row = allocate(sizeof *row);
    if (!row || !assign(row, from, ansi)) return row ? free_row(row) : (void)0, -1;
    if (from->mask & LVIF_STATE) row->state = from->state & from->state_mask & ~(LVIS_SELECTED | LVIS_FOCUSED);
    if (t->extended & EX_CHECKBOXES && !(row->state & LVIS_STATEIMAGE)) row->state |= 0x1000;
    int at = from->index > t->count ? t->count : from->index;
    const u32 sorted = style_of(h) & (LVS_SORTUP | LVS_SORTDOWN);
    if (sorted && row->count && row->cells[0].text)
        for (at = 0; at < t->count; ++at) {
            const Row *other = t->rows[at];
            const int order = other->count && other->cells[0].text ? compare_texts(other->cells[0].text, row->cells[0].text) : 0;
            if (sorted & LVS_SORTUP ? order > 0 : order < 0) break;
        }
    for (int i = t->count; i > at; --i) t->rows[i] = t->rows[i - 1];
    t->rows[at] = row;
    ++t->count;
    if (t->focus >= at) ++t->focus;
    if (t->mark >= at) ++t->mark;
    t->cell_width = 0;
    refresh(h, t);
    tell_list(h, LVN_INSERTITEM, (ListNotice){.item = at, .data = row->data});
    if (from->mask & LVIF_STATE && from->state & from->state_mask & 3) set_state(h, at, from->state_mask & 3, from->state);
    return at;
}
static int remove_item(uintptr_t h, int i, int quiet) {
    List *t = list_of(h);
    if (!t || !valid(t, i) || !t->rows) return 0;
    if (!quiet) tell_list(h, LVN_DELETEITEM, (ListNotice){.item = i, .data = data_of(t, i)});
    if (!(t = list_of(h)) || !valid(t, i)) return 0;
    Row *row = t->rows[i];
    --t->count;
    for (int k = i; k < t->count; ++k) t->rows[k] = t->rows[k + 1];
    free_row(row);
    // The focus goes to the item that takes the place.
    if (t->focus > i || t->focus == t->count) --t->focus;
    if (t->mark > i || t->mark == t->count) --t->mark;
    t->cell_width = 0;
    refresh(h, t);
    return 1;
}
static void remove_all(uintptr_t h) {
    List *t = list_of(h);
    if (!t->rows) {
        t->count = 0;
    } else if (t->count) {
        const int quiet = tell_list(h, LVN_DELETEALLITEMS, (ListNotice){.item = -1}) != 0;
        while ((t = list_of(h)) && t->count && remove_item(h, t->count - 1, quiet)) {}
        if (!t) return;
    }
    t->focus = t->mark = -1;
    t->top = t->left = 0;
    refresh(h, t);
}
static int set_count(uintptr_t h, List *t, uintptr_t count) {
    if (!is_virtual(h)) return 1;
    if (count > VIRTUAL_LIMIT) return 0;
    uint8_t *states = count ? allocate(count) : NULL;
    if (count && !states) return 0;
    for (int i = 0; i < t->count && i < (int)count; ++i) states[i] = t->states[i];
    release(t->states);
    t->states = states, t->count = (int)count, t->cell_width = 0;
    if (t->focus >= t->count) t->focus = -1;
    if (t->mark >= t->count) t->mark = -1;
    return 1;
}
typedef int (__stdcall *Order)(uintptr_t, uintptr_t, uintptr_t);
// Stable, and the list stays complete while the program compares.
static int sort_items(uintptr_t h, Order order, uintptr_t argument, int by_index) {
    List *t = list_of(h);
    const int count = t->count;
    if (!order || !t->rows) return 0;
    if (count < 2) return 1;
    int *a = allocate(2 * count * sizeof *a), *b = a + count;
    if (!a) return 0;
    int *whole = a;
    for (int i = 0; i < count; ++i) a[i] = i;
    for (int run = 1; run < count; run *= 2) {
        for (int from = 0; from < count; from += 2 * run) {
            const int middle = from + run < count ? from + run : count, end = middle + run < count ? middle + run : count;
            for (int x = from, y = middle, to = from; to < end; ++to) {
                int second = x == middle;
                if (!second && y < end) {
                    second = order(by_index ? (uintptr_t)a[x] : data_of(t, a[x]), by_index ? (uintptr_t)a[y] : data_of(t, a[y]), argument) > 0;
                    if (!(t = list_of(h)) || t->count != count) return release(whole), 0;
                }
                b[to] = a[second ? y++ : x++];
            }
        }
        int *other = a; a = b, b = other;
    }
    Row **rows = allocate(t->room * sizeof *rows);
    if (rows) {
        int focus = -1, mark = -1;
        for (int i = 0; i < count; ++i) {
            rows[i] = t->rows[a[i]];
            if (a[i] == t->focus) focus = i;
            if (a[i] == t->mark) mark = i;
        }
        release(t->rows);
        t->rows = rows, t->focus = focus, t->mark = mark;
        refresh(h, t);
    }
    release(whole);
    return rows != NULL;
}
